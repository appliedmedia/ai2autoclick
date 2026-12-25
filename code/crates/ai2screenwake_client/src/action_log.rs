// action_log.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Private write-ahead history and an append-only readable log for the owner run.

use crate::contract::{
    ActionJournal, Fault, JournalAppend, JournalEntry, JournalHistory, KvEnvelope,
    LOG_MEMORY_LIMIT, ReadableLog, ReadableLogFormatter,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    ffi::{CStr, CString},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
        },
    },
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

const VERSION: u8 = 1;
pub(crate) const FILE_LIMIT: u64 = 1024 * 1024;
pub(crate) const FRAME_HEADER_BYTES: u64 = 36;
const RECORD_LIMIT: usize = 256 * 1024;
const ACTIVE: &str = "actions.journal";
const PREVIOUS: &str = "actions.previous";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u8,
    sequence: u64,
    envelope: KvEnvelope,
}

/// Encode the canonical stored payload; framers and boundary tests share this codec.
pub(crate) fn encode_entry(sequence: u64, envelope: &KvEnvelope) -> Result<Vec<u8>, Fault> {
    let bytes = serde_json::to_vec(&Stored {
        version: VERSION,
        sequence,
        envelope: envelope.clone(),
    })
    .map_err(|_| {
        Fault::new(
            "journal_encoding",
            "Cannot encode the owner journal entry.",
            false,
        )
    })?;
    if bytes.len() > RECORD_LIMIT {
        return Err(Fault::new(
            "journal_entry_large",
            "Owner journal entry exceeds its record limit.",
            false,
        ));
    }
    Ok(bytes)
}

fn io_fault(error: io::Error) -> Fault {
    Fault::new(
        "journal_io",
        &format!("Owner journal I/O failed ({:?}).", error.kind()),
        false,
    )
}

fn corrupt() -> Fault {
    Fault::new(
        "journal_corrupt",
        "The owner journal is corrupt; its bytes were preserved.",
        false,
    )
}

fn read_record(file: &mut File, bytes: &mut [u8]) -> Result<(), Fault> {
    file.read_exact(bytes).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            corrupt()
        } else {
            io_fault(error)
        }
    })
}

fn private_file(metadata: &fs::Metadata, uid: u32) -> bool {
    metadata.is_file()
        && metadata.uid() == uid
        && metadata.mode() & 0o7777 == 0o600
        && metadata.nlink() == 1
}

fn validate(file: &File, uid: u32) -> Result<u64, Fault> {
    let metadata = file.metadata().map_err(io_fault)?;
    if !private_file(&metadata, uid) {
        return Err(Fault::new(
            "journal_unsafe",
            "The owner journal is not a private owned regular file.",
            false,
        ));
    }
    if metadata.len() > FILE_LIMIT {
        return Err(Fault::new(
            "journal_too_large",
            "The owner journal exceeds its retained-file limit.",
            false,
        ));
    }
    Ok(metadata.len())
}

fn scan(
    path: &Path,
    uid: u32,
    recent: &mut VecDeque<JournalEntry>,
    next: &mut Option<u64>,
) -> Result<(), Fault> {
    let mut file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io_fault(error)),
    };
    validate(&file, uid)?;
    loop {
        let mut size = [0_u8; 4];
        match file.read(&mut size[..1]) {
            Ok(0) => break,
            Ok(1) => {}
            Ok(_) => unreachable!("one-byte read"),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(io_fault(error)),
        }
        read_record(&mut file, &mut size[1..])?;
        let size = u32::from_be_bytes(size) as usize;
        if size == 0 || size > RECORD_LIMIT {
            return Err(corrupt());
        }
        let mut checksum = [0_u8; 32];
        read_record(&mut file, &mut checksum)?;
        let mut bytes = vec![0_u8; size];
        read_record(&mut file, &mut bytes)?;
        if Sha256::digest(&bytes).as_slice() != checksum {
            return Err(corrupt());
        }
        let record: Stored = serde_json::from_slice(&bytes).map_err(|_| corrupt())?;
        if record.version != VERSION || next.is_some_and(|next| next != record.sequence) {
            return Err(corrupt());
        }
        record.envelope.validate_history().map_err(|_| corrupt())?;
        *next = Some(record.sequence.checked_add(1).ok_or_else(corrupt)?);
        recent.push_back(JournalEntry {
            sequence: record.sequence,
            envelope: record.envelope,
        });
        if recent.len() > LOG_MEMORY_LIMIT {
            recent.pop_front();
        }
    }
    Ok(())
}

fn active(path: &Path, uid: u32) -> Result<(File, u64), Fault> {
    let file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
        .map_err(io_fault)?;
    let size = validate(&file, uid)?;
    Ok((file, size))
}

struct State {
    file: File,
    bytes: u64,
    next: u64,
    recent: VecDeque<JournalEntry>,
    failed: bool,
    readable: Readable,
}

/// Readable diagnostics have independent health; they never gate power or replay.
enum Readable {
    Pending(Result<PathBuf, Fault>),
    Open(ReadableFile),
    Failed(Fault),
}

/// One exclusive file descriptor for the life of the run.
struct ReadableFile {
    path: String,
    file: File,
    bytes: u64,
    labels: ReadableLogFormatter,
}

fn readable_io(error: io::Error) -> Fault {
    Fault::new(
        "readable_log_io",
        &format!("Could not access the readable log ({:?}).", error.kind()),
        true,
    )
}

fn readable_unsafe() -> Fault {
    Fault::new(
        "readable_log_unsafe",
        "The readable log is not private or does not belong to this run.",
        true,
    )
}

fn open_readable_at(directory: &File, name: &CStr, flags: libc::c_int) -> io::Result<File> {
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
            0o600 as libc::c_int,
        )
    };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

/// Open or create each directory relative to its verified, non-symlink parent.
fn readable_parent(path: &Path, uid: u32, create: bool) -> Result<(File, CString), Fault> {
    let mut directory = File::open("/").map_err(readable_io)?;
    let mut components = path.parent().ok_or_else(readable_unsafe)?.components();
    if components.next() != Some(Component::RootDir) {
        return Err(readable_unsafe());
    }
    for component in components {
        let Component::Normal(name) = component else {
            return Err(readable_unsafe());
        };
        let name = CString::new(name.as_bytes()).map_err(|_| readable_unsafe())?;
        let open = || open_readable_at(&directory, &name, libc::O_RDONLY | libc::O_DIRECTORY);
        directory = match open() {
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                if unsafe { libc::mkdirat(directory.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() != io::ErrorKind::AlreadyExists {
                        return Err(readable_io(error));
                    }
                }
                open().map_err(readable_io)?
            }
            result => result.map_err(readable_io)?,
        };
    }
    let metadata = directory.metadata().map_err(readable_io)?;
    if metadata.uid() != uid || metadata.mode() & 0o7777 != 0o700 {
        return Err(readable_unsafe());
    }
    let name = path.file_name().ok_or_else(readable_unsafe)?;
    Ok((
        directory,
        CString::new(name.as_bytes()).map_err(|_| readable_unsafe())?,
    ))
}

/// Open a private readable file without following a parent or final symlink.
pub(crate) fn open_readable_log(path: &Path, uid: u32) -> Result<(File, fs::Metadata), Fault> {
    let (directory, name) = readable_parent(path, uid, false)?;
    let file = open_readable_at(&directory, &name, libc::O_RDONLY).map_err(|error| {
        match (error.kind(), error.raw_os_error()) {
            (io::ErrorKind::NotFound, _) => {
                Fault::new("readable_log_missing", "The readable log is missing.", true)
            }
            (_, Some(libc::ELOOP)) => Fault::new(
                "readable_log_symlink",
                "The readable log is a symbolic link.",
                true,
            ),
            _ => readable_io(error),
        }
    })?;
    let metadata = file.metadata().map_err(readable_io)?;
    if !private_file(&metadata, uid) {
        return Err(readable_unsafe());
    }
    Ok((file, metadata))
}

impl ReadableFile {
    /// Claim the run's timestamped name without opening or replacing an existing file.
    fn create(path: &Path, uid: u32) -> Result<Self, Fault> {
        let absolute = path.to_str().ok_or_else(readable_unsafe)?;
        if absolute.contains(['\r', '\n']) {
            return Err(readable_unsafe());
        }
        let (directory, name) = readable_parent(path, uid, true)?;
        let mut file = open_readable_at(
            &directory,
            &name,
            libc::O_WRONLY | libc::O_APPEND | libc::O_CREAT | libc::O_EXCL,
        )
        .map_err(readable_io)?;
        if !private_file(&file.metadata().map_err(readable_io)?, uid) {
            return Err(readable_unsafe());
        }
        let header = format!("{absolute}\n");
        file.write_all(header.as_bytes()).map_err(readable_io)?;
        Ok(Self {
            path: absolute.into(),
            file,
            bytes: header.len() as u64,
            labels: ReadableLogFormatter::default(),
        })
    }

    /// Append exactly one metadata line, never an older journal record or payload.
    fn append(&mut self, uid: u32, sequence: u64, envelope: &KvEnvelope) -> Result<(), Fault> {
        let metadata = self.file.metadata().map_err(readable_io)?;
        if !private_file(&metadata, uid) || metadata.len() != self.bytes {
            return Err(readable_unsafe());
        }
        let line = self.labels.line(sequence, envelope)?;
        self.file.write_all(line.as_bytes()).map_err(readable_io)?;
        self.bytes += line.len() as u64;
        Ok(())
    }

    /// Verify that the name still opens the original private file.
    fn snapshot(&self, uid: u32) -> Result<ReadableLog, Fault> {
        let (_, named) = open_readable_log(Path::new(&self.path), uid)?;
        let original = self.file.metadata().map_err(readable_io)?;
        if (named.dev(), named.ino(), named.len()) != (original.dev(), original.ino(), self.bytes) {
            return Err(readable_unsafe());
        }
        Ok(ReadableLog {
            path: self.path.clone(),
            bytes: self.bytes,
            device: named.dev(),
            inode: named.ino(),
        })
    }
}

impl Readable {
    /// Return a fault only when it first occurs, and do not continue across a gap.
    fn append(&mut self, uid: u32, sequence: u64, envelope: &KvEnvelope) -> Option<Fault> {
        let result = match self {
            Self::Pending(path) => path.clone().and_then(|path| {
                let mut log = ReadableFile::create(&path, uid)?;
                log.append(uid, sequence, envelope)?;
                *self = Self::Open(log);
                Ok(())
            }),
            Self::Open(log) => log.append(uid, sequence, envelope),
            Self::Failed(_) => return None,
        };
        if let Err(fault) = result {
            *self = Self::Failed(fault.clone());
            return Some(fault);
        }
        None
    }

    /// Keep unsafe destinations closed after the first failed verification.
    fn snapshot(&mut self, uid: u32) -> Result<Option<ReadableLog>, Fault> {
        match self {
            Self::Pending(_) => Ok(None),
            Self::Open(log) => match log.snapshot(uid) {
                Ok(file) => Ok(Some(file)),
                Err(fault) => {
                    *self = Self::Failed(fault.clone());
                    Err(fault)
                }
            },
            Self::Failed(fault) => Err(fault.clone()),
        }
    }
}

/// One owner-locked journal plus one bounded archive, both private and checksummed.
pub(crate) struct FileJournal {
    active: PathBuf,
    previous: PathBuf,
    uid: u32,
    state: Mutex<State>,
    #[cfg(test)]
    pub(crate) sync_binary_data: bool,
}

impl FileJournal {
    pub(crate) fn open_with_readable_log(
        directory: &Path,
        uid: u32,
        readable: Result<PathBuf, Fault>,
    ) -> Result<Self, Fault> {
        let active_path = directory.join(ACTIVE);
        let previous = directory.join(PREVIOUS);
        let mut recent = VecDeque::new();
        let mut next = None;
        scan(&previous, uid, &mut recent, &mut next)?;
        scan(&active_path, uid, &mut recent, &mut next)?;
        let (file, bytes) = active(&active_path, uid)?;
        Ok(Self {
            active: active_path,
            previous,
            uid,
            #[cfg(test)]
            sync_binary_data: true,
            state: Mutex::new(State {
                file,
                bytes,
                next: next.unwrap_or(0),
                recent,
                failed: false,
                readable: Readable::Pending(readable),
            }),
        })
    }

    /// Keep the production append path identical when its test removes only the disk flush.
    fn sync_active(&self, file: &File) -> io::Result<()> {
        #[cfg(test)]
        if !self.sync_binary_data {
            return Ok(());
        }
        file.sync_data()
    }

    fn write(&self, state: &mut State, sequence: u64, envelope: &KvEnvelope) -> Result<(), Fault> {
        if sequence != state.next {
            return Err(Fault::new(
                "journal_sequence",
                "Owner journal append order is inconsistent.",
                false,
            ));
        }
        let bytes = encode_entry(sequence, envelope)?;
        let size = u32::try_from(bytes.len()).map_err(|_| {
            Fault::new(
                "journal_entry_large",
                "Owner journal entry length is invalid.",
                false,
            )
        })?;
        let framed = u64::from(size) + FRAME_HEADER_BYTES;
        if state.bytes > 0 && state.bytes + framed > FILE_LIMIT {
            state.file.sync_all().map_err(io_fault)?;
            match OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
                .open(&self.previous)
            {
                Ok(previous) => {
                    validate(&previous, self.uid)?;
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(io_fault(error)),
            }
            fs::rename(&self.active, &self.previous).map_err(io_fault)?;
            let (file, count) = active(&self.active, self.uid)?;
            if count != 0 {
                return Err(corrupt());
            }
            state.file = file;
            state.bytes = 0;
        }
        state
            .file
            .write_all(&size.to_be_bytes())
            .map_err(io_fault)?;
        state
            .file
            .write_all(&Sha256::digest(&bytes))
            .map_err(io_fault)?;
        state.file.write_all(&bytes).map_err(io_fault)?;
        self.sync_active(&state.file).map_err(io_fault)?;
        state.bytes += framed;
        state.next = sequence.checked_add(1).ok_or_else(|| {
            Fault::new(
                "journal_sequence",
                "Owner journal sequence is exhausted.",
                false,
            )
        })?;
        state.recent.push_back(JournalEntry {
            sequence,
            envelope: envelope.clone(),
        });
        if state.recent.len() > LOG_MEMORY_LIMIT {
            state.recent.pop_front();
        }
        Ok(())
    }
}

impl ActionJournal for FileJournal {
    fn history(&self) -> Result<JournalHistory, Fault> {
        let state = self.state.lock().expect("journal state poisoned");
        Ok(JournalHistory {
            entries: state.recent.iter().cloned().collect(),
            next_sequence: state.next,
        })
    }

    fn append(&self, sequence: u64, envelope: &KvEnvelope) -> Result<JournalAppend, Fault> {
        let mut state = self.state.lock().expect("journal state poisoned");
        if state.failed {
            return Err(Fault::new(
                "journal_unavailable",
                "The owner journal already failed.",
                false,
            ));
        }
        if let Err(fault) = self.write(&mut state, sequence, envelope) {
            state.failed = true;
            return Err(fault);
        }
        Ok(JournalAppend {
            readable_error: state.readable.append(self.uid, sequence, envelope),
        })
    }

    fn readable_log(&self) -> Result<Option<ReadableLog>, Fault> {
        self.state
            .lock()
            .expect("journal state poisoned")
            .readable
            .snapshot(self.uid)
    }
}
// end action_log.rs
