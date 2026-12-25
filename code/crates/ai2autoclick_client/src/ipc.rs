// ipc.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Private same-user owner Unix socket IPC; discovery never launches an offline owner.

use crate::{
    action_log::FileJournal,
    contract::{
        Action, Clicking, ControlResult, CorrelationId, Empty, Fault, KvEnvelope, ObservationSink,
        OwnerControl, OwnerLocation, PreparedAction, Registry, RegistryBuilder, StartupError,
        Status,
    },
    runtime::{OwnerRuntime, RuntimeDeps},
};
use ai2autoclick_native::launch::OwnerLauncher;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Read, Write},
    mem,
    net::Shutdown,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Maximum UTF-8 envelope body, excluding the four-byte big-endian prefix.
pub const MAX_FRAME_BYTES: usize = 64 * 1024;
/// Maximum admitted but unsettled requests for one peer.
pub const MAX_OUTSTANDING: usize = 32;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const WIRE_PREFACE: &[u8; 4] = b"AC01";

/// Bind the OS effective UID to a native-supplied login-session directory.
pub fn for_current_user(directory: PathBuf) -> OwnerLocation {
    OwnerLocation {
        directory,
        uid: unsafe { libc::geteuid() },
    }
}

/// Encode one canonical `KvEnvelope` with a 4-byte big-endian length prefix.
pub fn encode_frame(envelope: &KvEnvelope) -> Result<Vec<u8>, Fault> {
    let body = serde_json::to_vec(envelope)
        .map_err(|_| Fault::new("invalid_frame", "Cannot encode the owner frame.", true))?;
    if body.is_empty() || body.len() > MAX_FRAME_BYTES {
        return Err(Fault::new(
            "frame_too_large",
            "The owner frame exceeds 64 KiB.",
            true,
        ));
    }
    let size = u32::try_from(body.len())
        .map_err(|_| Fault::new("frame_too_large", "The owner frame is too large.", true))?;
    let mut frame = size.to_be_bytes().to_vec();
    frame.extend(body);
    Ok(frame)
}

/// Decode one length-prefixed `KvEnvelope` from a connected stream.
pub fn read_frame(stream: &mut UnixStream) -> io::Result<Option<KvEnvelope>> {
    let mut len_bytes = [0_u8; 4];
    match stream.read_exact(&mut len_bytes) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let size = u32::from_be_bytes(len_bytes) as usize;
    if size == 0 || size > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid IPC frame size",
        ));
    }
    let mut body = vec![0_u8; size];
    stream.read_exact(&mut body)?;
    let envelope: KvEnvelope = serde_json::from_slice(&body)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid envelope JSON"))?;
    Ok(Some(envelope))
}

/// Verify the remote Unix socket peer belongs to `expected` effective UID.
pub fn validate_peer(stream: &UnixStream, expected: u32) -> Result<(), Fault> {
    #[cfg(target_os = "macos")]
    let uid = {
        let mut uid = 0;
        let mut gid = 0;
        if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } != 0 {
            return Err(Fault::new(
                "peer_identity_failed",
                "Cannot verify the owner peer.",
                true,
            ));
        }
        uid
    };
    #[cfg(not(target_os = "macos"))]
    let uid = {
        let mut credential: libc::ucred = unsafe { mem::zeroed() };
        let mut size = mem::size_of::<libc::ucred>() as libc::socklen_t;
        if unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut credential as *mut libc::ucred).cast(),
                &mut size,
            )
        } != 0
        {
            return Err(Fault::new(
                "peer_identity_failed",
                "Cannot verify the owner peer.",
                true,
            ));
        }
        credential.uid
    };
    if uid != expected {
        return Err(Fault::new(
            "foreign_peer",
            "The owner peer belongs to another user.",
            false,
        ));
    }
    Ok(())
}

fn ensure_private_dir(path: &Path, uid: u32) -> Result<(), Fault> {
    if let Err(error) = DirBuilder::new().mode(0o700).recursive(true).create(path) {
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(Fault::new(
                "runtime_dir_failed",
                &format!("Cannot create runtime directory ({:?}).", error.kind()),
                false,
            ));
        }
    }
    let metadata = fs::symlink_metadata(path).map_err(|_| {
        Fault::new(
            "runtime_dir_failed",
            "Cannot inspect runtime directory.",
            false,
        )
    })?;
    if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
        return Err(Fault::new(
            "runtime_dir_unsafe",
            "Runtime directory is not private to the current user.",
            false,
        ));
    }
    Ok(())
}

fn socket_address(path: &Path) -> io::Result<libc::sockaddr_un> {
    let bytes = path.as_os_str().as_bytes();
    let mut address: libc::sockaddr_un = unsafe { mem::zeroed() };
    if bytes.is_empty() || bytes.contains(&0) || bytes.len() >= address.sun_path.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "owner socket path is too long or invalid",
        ));
    }
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    #[cfg(target_os = "macos")]
    {
        address.sun_len = mem::size_of::<libc::sockaddr_un>() as u8;
    }
    for (out, byte) in address.sun_path.iter_mut().zip(bytes) {
        *out = *byte as libc::c_char;
    }
    Ok(address)
}

fn connect_once(path: &Path, uid: u32) -> io::Result<UnixStream> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_socket() || metadata.uid() != uid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "socket path is not an owned Unix socket",
        ));
    }
    let address = socket_address(path)?;
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let _ = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
    let rc = unsafe {
        libc::connect(
            fd.as_raw_fd(),
            (&address as *const libc::sockaddr_un).cast(),
            mem::size_of_val(&address) as libc::socklen_t,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut stream = unsafe { UnixStream::from_raw_fd(fd.as_raw_fd()) };
    mem::forget(fd);
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    validate_peer(&stream, uid)
        .map_err(|fault| io::Error::new(io::ErrorKind::PermissionDenied, fault.message))?;
    stream.write_all(WIRE_PREFACE)?;
    stream.flush()?;
    let mut reply = [0_u8; 4];
    stream.read_exact(&mut reply)?;
    if &reply != WIRE_PREFACE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid owner wire preface",
        ));
    }
    Ok(stream)
}

/// Running single-instance owner bound to a private login-session lock and Unix socket.
pub struct OwnerServer {
    runtime: OwnerRuntime,
    socket_path: PathBuf,
    _lock: File,
    stopping: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

impl OwnerServer {
    /// Claim the single-instance lock, open the SHA-256 journal, and bind the Unix socket.
    pub fn bind(
        location: OwnerLocation,
        readable_log: Result<PathBuf, Fault>,
        mut deps: RuntimeDeps,
    ) -> Result<Self, StartupError> {
        ensure_private_dir(&location.directory, location.uid)
            .map_err(|fault| StartupError(fault.message))?;
        let lock_path = location.directory.join("owner.lock");
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(&lock_path)
            .map_err(|error| StartupError(format!("cannot open owner lock: {error}")))?;
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(StartupError(
                "another AI2AutoClick owner is already active in this session".into(),
            ));
        }
        if deps.journal.is_none() {
            let journal = FileJournal::open_with_readable_log(
                &location.directory,
                location.uid,
                readable_log,
            )
            .map_err(|fault| StartupError(fault.message))?;
            deps.journal = Some(Arc::new(journal));
        }
        let runtime = OwnerRuntime::start(deps)?;
        let socket_path = location.directory.join("owner.sock");
        if socket_path.exists() {
            let _ = fs::remove_file(&socket_path);
        }
        let listener = UnixListener::bind(&socket_path)
            .map_err(|error| StartupError(format!("cannot bind owner socket: {error}")))?;
        fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600))
            .map_err(|error| StartupError(format!("cannot secure owner socket: {error}")))?;
        listener
            .set_nonblocking(true)
            .map_err(|error| StartupError(error.to_string()))?;

        let stopping = Arc::new(AtomicBool::new(false));
        let thread_stopping = stopping.clone();
        let registry = runtime.registry().clone();
        let uid = location.uid;
        let accept_thread = thread::Builder::new()
            .name("autoclick-ipc-accept".into())
            .spawn(move || {
                while !thread_stopping.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let peer_registry = registry.clone();
                            let peer_stopping = thread_stopping.clone();
                            let _ = thread::Builder::new()
                                .name("autoclick-ipc-peer".into())
                                .spawn(move || {
                                    handle_peer(stream, uid, peer_registry, peer_stopping);
                                });
                        }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(15));
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|error| StartupError(error.to_string()))?;

        Ok(Self {
            runtime,
            socket_path,
            _lock: lock,
            stopping,
            accept_thread: Some(accept_thread),
        })
    }

    /// Borrow the underlying single-owner `OwnerRuntime`.
    pub fn runtime(&self) -> &OwnerRuntime {
        &self.runtime
    }
}

impl Drop for OwnerServer {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
        let _ = fs::remove_file(&self.socket_path);
    }
}

struct PeerSink {
    writer: Arc<Mutex<UnixStream>>,
    tracked: Arc<Mutex<HashSet<CorrelationId>>>,
}

impl ObservationSink for PeerSink {
    fn observed(&self, envelope: KvEnvelope) {
        let Ok(Some(settlement)) = envelope.payload::<Clicking::Session::Request::End>() else {
            return;
        };
        let is_ours = self
            .tracked
            .lock()
            .expect("peer tracked poisoned")
            .remove(&settlement.correlation);
        if !is_ours {
            return;
        }
        if let Ok(frame) = encode_frame(&envelope) {
            if let Ok(mut writer) = self.writer.lock() {
                let _ = writer.write_all(&frame);
                let _ = writer.flush();
            }
        }
    }
}

fn handle_peer(
    mut stream: UnixStream,
    expected_uid: u32,
    registry: Registry,
    stopping: Arc<AtomicBool>,
) {
    if stream.set_nonblocking(false).is_err()
        || stream.set_read_timeout(Some(IO_TIMEOUT)).is_err()
        || stream.set_write_timeout(Some(IO_TIMEOUT)).is_err()
        || validate_peer(&stream, expected_uid).is_err()
    {
        return;
    }
    let mut preface = [0_u8; 4];
    if stream.read_exact(&mut preface).is_err() || &preface != WIRE_PREFACE {
        return;
    }
    if stream.write_all(WIRE_PREFACE).is_err() || stream.flush().is_err() {
        return;
    }
    let Ok(writer_stream) = stream.try_clone() else {
        return;
    };
    let writer = Arc::new(Mutex::new(writer_stream));
    let tracked = Arc::new(Mutex::new(HashSet::<CorrelationId>::new()));
    let _subscription = registry.subscribe(Arc::new(PeerSink {
        writer: writer.clone(),
        tracked: tracked.clone(),
    }));
    while !stopping.load(Ordering::Acquire) {
        match read_frame(&mut stream) {
            Ok(Some(envelope)) => {
                if let Ok(correlation) = envelope.correlation() {
                    let mut set = tracked.lock().expect("peer tracked poisoned");
                    if set.len() < MAX_OUTSTANDING {
                        set.insert(correlation);
                    } else {
                        continue;
                    }
                }
                registry.emit_envelope(envelope);
            }
            Ok(None) => break,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => break,
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
}

/// Client connector used by `ai2autoclick-mcp` to talk to the local owner over Unix sockets.
pub struct OwnerConnection {
    location: OwnerLocation,
    launcher: Arc<dyn OwnerLauncher>,
    local_registry: Registry,
    pending: Arc<Mutex<HashMap<CorrelationId, std::sync::mpsc::Sender<ControlResult>>>>,
    stream: Mutex<Option<UnixStream>>,
}

impl OwnerConnection {
    /// Create a lazy connector for `location` and `launcher`; does not launch on creation.
    pub fn new(
        location: OwnerLocation,
        launcher: Arc<dyn OwnerLauncher>,
    ) -> Result<Self, StartupError> {
        let local_registry = RegistryBuilder::default().build()?;
        Ok(Self {
            location,
            launcher,
            local_registry,
            pending: Arc::new(Mutex::new(HashMap::new())),
            stream: Mutex::new(None),
        })
    }

    fn socket_path(&self) -> PathBuf {
        self.location.directory.join("owner.sock")
    }

    /// Query an already-running owner if present; NEVER launches the app when offline.
    pub fn query_without_launch(&self) -> ControlResult {
        let path = self.socket_path();
        let Ok(mut stream) = connect_once(&path, self.location.uid) else {
            return ControlResult {
                status: Some(Status::off()),
                error: None,
            };
        };
        match self.roundtrip_on_stream::<Clicking::Session::Query::Begin>(&mut stream, Empty {}) {
            Ok(result) => result,
            Err(_) => ControlResult {
                status: Some(Status::off()),
                error: None,
            },
        }
    }

    /// Connect to an existing owner or launch the bundled app Off, then send a typed control.
    pub fn send_control<C: OwnerControl>(&self, payload: C::Payload) -> ControlResult {
        let mut guard = self.stream.lock().expect("ipc client stream poisoned");
        if let Some(stream) = guard.as_mut() {
            if let Ok(result) = self.roundtrip_on_stream::<C>(stream, payload.clone()) {
                return result;
            }
            *guard = None;
        }
        let path = self.socket_path();
        let mut stream = match connect_once(&path, self.location.uid) {
            Ok(stream) => stream,
            Err(_) => {
                if let Err(fault) = self.launcher.launch() {
                    return ControlResult {
                        status: None,
                        error: Some(fault),
                    };
                }
                let deadline = Instant::now() + CONNECT_TIMEOUT;
                loop {
                    if let Ok(stream) = connect_once(&path, self.location.uid) {
                        break stream;
                    }
                    if Instant::now() >= deadline {
                        return ControlResult {
                            status: None,
                            error: Some(Fault::new(
                                "owner_connect_timeout",
                                "Timed out waiting for the AI2AutoClick owner socket.",
                                true,
                            )),
                        };
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            }
        };
        let outcome = match self.roundtrip_on_stream::<C>(&mut stream, payload) {
            Ok(result) => result,
            Err(fault) => ControlResult {
                status: None,
                error: Some(fault),
            },
        };
        *guard = Some(stream);
        outcome
    }

    fn roundtrip_on_stream<C: Action>(
        &self,
        stream: &mut UnixStream,
        payload: C::Payload,
    ) -> Result<ControlResult, Fault> {
        let prepared: PreparedAction<C> = self.local_registry.prepare::<C>(payload)?;
        let correlation = prepared.correlation();
        let captured = Arc::new(Mutex::new(None::<KvEnvelope>));
        let sink_slot = captured.clone();
        struct CaptureOne(Arc<Mutex<Option<KvEnvelope>>>);
        impl ObservationSink for CaptureOne {
            fn observed(&self, envelope: KvEnvelope) {
                let mut slot = self.0.lock().expect("capture slot poisoned");
                if slot.is_none() {
                    *slot = Some(envelope);
                }
            }
        }
        let _sub = self
            .local_registry
            .subscribe(Arc::new(CaptureOne(sink_slot)));
        self.local_registry.emit_prepared(prepared);
        let envelope = captured
            .lock()
            .expect("capture slot poisoned")
            .take()
            .ok_or_else(|| {
                Fault::new(
                    "ipc_encode_failed",
                    "Could not capture local envelope.",
                    true,
                )
            })?;
        let frame = encode_frame(&envelope)?;
        stream
            .write_all(&frame)
            .and_then(|()| stream.flush())
            .map_err(|_| {
                Fault::new(
                    "ipc_write_failed",
                    "Could not write control to owner socket.",
                    true,
                )
            })?;
        loop {
            let reply = read_frame(stream)
                .map_err(|_| {
                    Fault::new(
                        "ipc_read_failed",
                        "Could not read settlement from owner socket.",
                        true,
                    )
                })?
                .ok_or_else(|| {
                    Fault::new(
                        "ipc_closed",
                        "Owner closed the connection before settlement.",
                        true,
                    )
                })?;
            if let Ok(Some(settlement)) = reply.payload::<Clicking::Session::Request::End>() {
                if settlement.correlation == correlation {
                    return Ok(settlement.result);
                }
            }
        }
    }

    /// Expose pending correlation count for diagnostics.
    pub fn pending_count(&self) -> usize {
        self.pending.lock().expect("pending lock poisoned").len()
    }
}
// end ipc.rs
