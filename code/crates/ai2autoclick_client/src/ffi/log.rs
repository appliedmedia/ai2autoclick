// log.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Safe read-only loader for the current run's verified `_ai2ac.log` file.

use crate::{action_log::open_readable_log, contract::LogSnapshot};
use std::{collections::HashMap, io::Read, os::unix::fs::MetadataExt, path::Path};

const MAX_READABLE_BYTES: u64 = 1024 * 1024;

/// Load the verified readable log file without following symlinks or mutating disk state.
pub(super) fn render_log_snapshot(
    snapshot: &LogSnapshot,
    uid: u32,
) -> (HashMap<String, String>, HashMap<String, bool>) {
    let mut text = HashMap::new();
    let mut flags = HashMap::new();
    text.insert("log_title".into(), "AI2AutoClick Log".into());
    flags.insert("log_visible".into(), true);

    if let Some(fault) = &snapshot.storage_error {
        text.insert("log_error".into(), fault.message.clone());
    }
    let Some(readable) = &snapshot.readable else {
        if !text.contains_key("log_error") {
            text.insert(
                "log_error".into(),
                "No readable log entries have been recorded yet.".into(),
            );
        }
        return (text, flags);
    };

    let path = Path::new(&readable.path);
    match open_readable_log(path, uid) {
        Ok((mut file, meta)) => {
            if meta.dev() != readable.device || meta.ino() != readable.inode {
                text.insert(
                    "log_error".into(),
                    "The readable log file changed unexpectedly.".into(),
                );
                return (text, flags);
            }
            let to_read = readable.bytes.min(MAX_READABLE_BYTES) as usize;
            let mut buffer = vec![0_u8; to_read];
            if file.read_exact(&mut buffer).is_ok() {
                let body = String::from_utf8_lossy(&buffer).into_owned();
                text.insert("log_text".into(), body);
            } else {
                text.insert(
                    "log_error".into(),
                    "Could not read the current session log.".into(),
                );
            }
        }
        Err(fault) => {
            text.insert("log_error".into(), fault.message);
        }
    }
    (text, flags)
}
// end log.rs
