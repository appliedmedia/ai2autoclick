// ipc.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Private same-user owner Unix socket IPC; offline discovery never launches and real errors surface explicitly.

use crate::{
    action_log::FileJournal,
    contract::{
        Clicking, ControlResult, CorrelationId, Empty, Fault, KvEnvelope, ObservationSink,
        OwnerControl, OwnerLocation, Registry, RegistryBuilder, StartupError, Status,
    },
    runtime::{OwnerRuntime, RuntimeDeps},
};
use ai2autoclick_native::launch::OwnerLauncher;
use std::{
    collections::HashSet,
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

enum ConnectOutcome {
    Connected(UnixStream),
    Offline,
    Error(Fault),
}

fn connect_once(path: &Path, uid: u32) -> ConnectOutcome {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return ConnectOutcome::Offline,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            return ConnectOutcome::Error(Fault::new(
                "ipc_permission_denied",
                "Permission denied accessing the owner socket.",
                false,
            ));
        }
        Err(error) => {
            return ConnectOutcome::Error(Fault::new(
                "ipc_connect_failed",
                &format!("Cannot inspect owner socket ({:?}).", error.kind()),
                true,
            ));
        }
    };
    if !metadata.file_type().is_socket() || metadata.uid() != uid {
        return ConnectOutcome::Error(Fault::new(
            "ipc_unsafe_socket",
            "Owner socket path is not a private socket owned by the current user.",
            false,
        ));
    }
    let address = match socket_address(path) {
        Ok(address) => address,
        Err(_) => {
            return ConnectOutcome::Error(Fault::new(
                "ipc_invalid_socket_path",
                "Owner socket path is invalid.",
                false,
            ));
        }
    };
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
    if fd < 0 {
        return ConnectOutcome::Error(Fault::new(
            "ipc_socket_failed",
            "Cannot create local IPC socket.",
            true,
        ));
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
        let error = io::Error::last_os_error();
        return match error.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => ConnectOutcome::Offline,
            io::ErrorKind::PermissionDenied => ConnectOutcome::Error(Fault::new(
                "ipc_permission_denied",
                "Permission denied connecting to the owner socket.",
                false,
            )),
            _ => ConnectOutcome::Error(Fault::new(
                "ipc_connect_failed",
                &format!("Cannot connect to owner socket ({:?}).", error.kind()),
                true,
            )),
        };
    }
    let mut stream = unsafe { UnixStream::from_raw_fd(fd.as_raw_fd()) };
    mem::forget(fd);
    if stream.set_read_timeout(Some(IO_TIMEOUT)).is_err()
        || stream.set_write_timeout(Some(IO_TIMEOUT)).is_err()
    {
        return ConnectOutcome::Error(Fault::new(
            "ipc_socket_config_failed",
            "Cannot configure local IPC timeouts.",
            true,
        ));
    }
    if let Err(fault) = validate_peer(&stream, uid) {
        return ConnectOutcome::Error(fault);
    }
    if stream.write_all(WIRE_PREFACE).is_err() || stream.flush().is_err() {
        return ConnectOutcome::Error(Fault::new(
            "ipc_handshake_failed",
            "Could not send owner IPC handshake.",
            true,
        ));
    }
    let mut reply = [0_u8; 4];
    if stream.read_exact(&mut reply).is_err() || &reply != WIRE_PREFACE {
        return ConnectOutcome::Error(Fault::new(
            "ipc_handshake_failed",
            "Owner IPC handshake did not match.",
            true,
        ));
    }
    ConnectOutcome::Connected(stream)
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
        deps: RuntimeDeps,
    ) -> Result<Self, StartupError> {
        Self::bind_with_observer(location, readable_log, deps, None)
    }

    /// Bind the owner server, attaching `initial_observer` before startup actions emit.
    pub fn bind_with_observer(
        location: OwnerLocation,
        readable_log: Result<PathBuf, Fault>,
        mut deps: RuntimeDeps,
        initial_observer: Option<Arc<dyn ObservationSink>>,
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
        let runtime = OwnerRuntime::start_with_observer(deps, initial_observer)?;
        let socket_path = location.directory.join("owner.sock");
        // Unlink unconditionally (ignoring NotFound) so stale sockets and dangling symlinks are removed.
        match fs::remove_file(&socket_path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(StartupError(format!(
                    "cannot remove stale owner socket: {error}"
                )));
            }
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
                // Check capacity BEFORE admitting; only insert into tracked after admit_ipc succeeds!
                let at_capacity =
                    tracked.lock().expect("peer tracked poisoned").len() >= MAX_OUTSTANDING;
                if at_capacity {
                    continue;
                }
                let Ok(correlation) = envelope.correlation() else {
                    let _ = registry.admit_ipc(envelope);
                    continue;
                };
                tracked
                    .lock()
                    .expect("peer tracked poisoned")
                    .insert(correlation.clone());
                if registry.admit_ipc(envelope).is_err() {
                    // Remove rejected correlation so invalid frames never leak tracked slots.
                    tracked
                        .lock()
                        .expect("peer tracked poisoned")
                        .remove(&correlation);
                }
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
            stream: Mutex::new(None),
        })
    }

    fn socket_path(&self) -> PathBuf {
        self.location.directory.join("owner.sock")
    }

    /// Query an already-running owner if present; returns `Status::off()` ONLY when offline (never launches).
    ///
    /// Live permission, peer-identity, handshake, or protocol failures surface explicitly with `status: None`.
    pub fn query_without_launch(&self) -> ControlResult {
        let path = self.socket_path();
        match connect_once(&path, self.location.uid) {
            ConnectOutcome::Offline => ControlResult {
                status: Some(Status::off()),
                error: None,
            },
            ConnectOutcome::Error(fault) => ControlResult {
                status: None,
                error: Some(fault),
            },
            ConnectOutcome::Connected(mut stream) => {
                match self
                    .roundtrip_on_stream::<Clicking::Session::Query::Begin>(&mut stream, Empty {})
                {
                    Ok(result) => result,
                    Err(fault) => ControlResult {
                        status: None,
                        error: Some(fault),
                    },
                }
            }
        }
    }

    /// Connect to an existing owner or launch the bundled app Off (ONLY on offline), then send one control.
    ///
    /// Never duplicates a mutating control after bytes were written, and caches `stream` ONLY on `Ok`.
    pub fn send_control<C: OwnerControl>(&self, payload: C::Payload) -> ControlResult {
        let mut guard = self.stream.lock().expect("ipc client stream poisoned");
        if let Some(mut existing) = guard.take() {
            match self.roundtrip_on_stream::<C>(&mut existing, payload) {
                Ok(result) => {
                    *guard = Some(existing);
                    return result;
                }
                Err(fault) => {
                    // Do not reconnect and blindly replay a mutating control; return explicit fault.
                    return ControlResult {
                        status: None,
                        error: Some(fault),
                    };
                }
            }
        }
        let path = self.socket_path();
        let mut stream = match connect_once(&path, self.location.uid) {
            ConnectOutcome::Connected(stream) => stream,
            ConnectOutcome::Error(fault) => {
                return ControlResult {
                    status: None,
                    error: Some(fault),
                };
            }
            ConnectOutcome::Offline => {
                if let Err(fault) = self.launcher.launch() {
                    return ControlResult {
                        status: None,
                        error: Some(fault),
                    };
                }
                let deadline = Instant::now() + CONNECT_TIMEOUT;
                loop {
                    match connect_once(&path, self.location.uid) {
                        ConnectOutcome::Connected(stream) => break stream,
                        ConnectOutcome::Error(fault) => {
                            return ControlResult {
                                status: None,
                                error: Some(fault),
                            };
                        }
                        ConnectOutcome::Offline => {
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
                }
            }
        };
        match self.roundtrip_on_stream::<C>(&mut stream, payload) {
            Ok(result) => {
                *guard = Some(stream);
                result
            }
            Err(fault) => ControlResult {
                status: None,
                error: Some(fault),
            },
        }
    }

    fn roundtrip_on_stream<C: OwnerControl>(
        &self,
        stream: &mut UnixStream,
        payload: C::Payload,
    ) -> Result<ControlResult, Fault> {
        let (correlation, envelope) = self.local_registry.encode_control::<C>(payload)?;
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
}
// end ipc.rs
