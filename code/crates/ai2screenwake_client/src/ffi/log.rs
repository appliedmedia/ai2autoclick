// log.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Rust-owned reading and one-shot native delivery of a verified log.

use super::RenderSink;
use crate::{
    action_log::open_readable_log,
    contract::{CorrelationId, Error, Fault, Log, ReadableLog, Registry, Ui, WeakEmitter},
};
use std::{
    collections::HashMap,
    io::Read,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{Arc, Mutex},
};

const READ_ERROR: &str = "readable_log_read_";

pub(super) fn is_read_fault(fault: &Fault) -> bool {
    fault.fault_code.starts_with(READ_ERROR)
}

fn read_fault(reason: &str, message: &str) -> Fault {
    Fault::new(&format!("{READ_ERROR}{reason}"), message, true)
}

fn read_document(source: &ReadableLog) -> Result<String, Fault> {
    let uid = unsafe { libc::geteuid() };
    let (file, metadata) = open_readable_log(Path::new(&source.path), uid).map_err(|fault| {
        read_fault(
            fault
                .fault_code
                .strip_prefix("readable_log_")
                .unwrap_or("io"),
            &fault.message,
        )
    })?;
    if (metadata.dev(), metadata.ino()) != (source.device, source.inode) {
        return Err(read_fault(
            "identity",
            "The log file no longer belongs to this run.",
        ));
    }
    if source.bytes == 0 {
        return Err(read_fault("empty", "The readable log is empty."));
    }
    let mut bytes = Vec::new();
    file.take(source.bytes)
        .read_to_end(&mut bytes)
        .map_err(|_| read_fault("io", "Reading the log failed."))?;
    if bytes.len() as u64 != source.bytes {
        return Err(read_fault(
            "short",
            "The readable log ended before its committed size.",
        ));
    }
    if bytes.last() != Some(&b'\n') {
        return Err(read_fault(
            "newline",
            "The last readable log line is incomplete.",
        ));
    }
    String::from_utf8(bytes).map_err(|_| read_fault("encoding", "The readable log is not UTF-8."))
}

#[derive(Default)]
struct Window {
    query: Option<(CorrelationId, WeakEmitter)>,
    visible: bool,
}

impl Window {
    fn present(
        &mut self,
        sink: &RenderSink,
        document: Option<(String, String)>,
        notice: Option<&str>,
    ) {
        self.visible = true;
        let mut packet = HashMap::new();
        if let Some((title, text)) = document {
            packet.insert("log_title".into(), title);
            packet.insert("log_text".into(), text);
        } else {
            packet.insert("log_title".into(), "ai2sw.log".into());
        }
        if let Some(notice) = notice {
            packet.insert("log_error".into(), notice.into());
        }
        sink.observer
            .observed(packet, HashMap::from([("log_visible".into(), true)]));
    }
}

/// Observe the current query and send its document once, outside the journaled payloads.
pub(super) fn observe(bus: &Registry, sink: &Arc<RenderSink>) {
    let window = Arc::new(Mutex::new(Window::default()));
    let request = window.clone();
    bus.observe_action::<Log::Session::History::Query>(move |_, events| {
        request.lock().expect("log window poisoned").query =
            Some((events.correlation(), events.downgrade_metadata()));
    });
    let source = window.clone();
    let native = Arc::downgrade(sink);
    bus.observe_action::<Log::Session::History::Snapshot>(move |snapshot, events| {
        let Some(native) = native.upgrade() else {
            return;
        };
        let mut window = source.lock().expect("log window poisoned");
        let Some((id, query)) = window.query.as_ref() else {
            return;
        };
        if id != &events.correlation() {
            return;
        }
        let Some(file) = snapshot.readable else {
            let notice = if snapshot.storage_error.is_some() {
                "Some history could not be saved."
            } else {
                "No readable log is available."
            };
            window.present(&native, None, Some(notice));
            return;
        };
        // The persistent registry dispatches on its Rust worker, not on the AppKit thread.
        let document = read_document(&file).and_then(|text| {
            Path::new(&file.path)
                .file_name()
                .and_then(|name| name.to_str())
                .map(|title| (title.to_owned(), text))
                .ok_or_else(|| read_fault("identity", "The readable log has no file name."))
        });
        match document {
            Ok(document) => {
                let notice = snapshot
                    .storage_error
                    .map(|_| "Some history could not be saved.");
                window.present(&native, Some(document), notice);
            }
            Err(fault) => {
                if let Some(query) = query.upgrade() {
                    query.error::<Error::Log::Storage::Occurred>(fault);
                }
            }
        }
    });
    let failure = window.clone();
    let native = Arc::downgrade(sink);
    bus.observe_action::<Error::Log::Storage::Occurred>(move |fault, events| {
        if is_read_fault(&fault)
            && let Some(native) = native.upgrade()
        {
            let mut window = failure.lock().expect("log window poisoned");
            if window
                .query
                .as_ref()
                .is_some_and(|(id, _)| id == &events.correlation())
            {
                window.present(&native, None, Some("The log could not be read."));
            }
        }
    });
    let native = Arc::downgrade(sink);
    bus.observe_action::<Ui::Log::Window::Dismissed>(move |_, _| {
        let mut window = window.lock().expect("log window poisoned");
        window.query = None;
        if std::mem::take(&mut window.visible)
            && let Some(native) = native.upgrade()
        {
            native.observer.observed(
                HashMap::new(),
                HashMap::from([("log_visible".into(), false)]),
            );
        }
    });
}
// end log.rs
