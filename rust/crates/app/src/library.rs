//! Parse documents and flush snapshots away from the window. The window owns
//! the queue and performs only the final rename, after checking cancellation.
use std::path::PathBuf;

use commit_bird_core::context::{Document, PendingImport, document_key, document_name};
use gpui_kit::*;

use crate::controller::{Store, StoreEvent};
use crate::model::{ContextFile, ReadingFile};

/// Documents nest, and what reads them calls itself for every level.
const STACK: usize = 16 << 20;

impl Store {
    /// Keep selection order. Check the persisted library for duplicates on the worker.
    pub fn add_files(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.state.access.locked() { return; }
        if self.state.stealth {
            return self.notify_user("Turn off stealth mode before importing documents.", true, cx);
        }
        if self.services.is_none() {
            return;
        }
        let waiting = !self.state.context_reading.is_empty();
        for key in paths.iter().map(|path| document_key(path)) {
            if self.state.context_reading.iter().any(|file| file.key == key) {
                continue;
            }
            self.files_seen += 1;
            self.state.context_reading.push(ReadingFile { id: self.files_seen, name: document_name(&key), key });
        }
        if !waiting {
            self.read_next_file(cx);
        }
        cx.notify();
    }

    pub fn stop_reading(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(at) = self.state.context_reading.iter().position(|file| file.id == id) else { return };
        self.state.context_reading.remove(at);
        // A stopped worker can finish, but cannot publish its temporary file.
        if at == 0 {
            self.read_next_file(cx);
        }
        cx.notify();
    }

    fn read_next_file(&mut self, cx: &mut Context<Self>) {
        let Some(ReadingFile { id, key, .. }) = self.state.context_reading.first().cloned() else {
            cx.emit(StoreEvent::ContextImported);
            return;
        };
        let Some(library) = self.services.as_ref().map(|s| s.context.clone()) else { return };
        let revision = self.context_revision;
        let (done, read) = async_channel::bounded(1);
        let _ = std::thread::Builder::new().name("read-document".into()).stack_size(STACK).spawn(move || {
            let result = library.has(&key).and_then(|exists| {
                if exists { Ok(None) } else { library.prepare_add(Document::read(&key)).map(Some) }
            });
            let _ = done.send_blocking(result);
        });
        cx.spawn(async move |this, cx| {
            let result = read.recv().await.unwrap_or_else(|_| Err("Could not read this document.".into()));
            let _ = this.update(cx, |store, cx| store.file_was_read(id, revision, result, cx));
        })
        .detach();
    }

    fn file_was_read(&mut self, id: u64, revision: u64, result: Result<Option<PendingImport>, String>, cx: &mut Context<Self>) {
        if self.state.context_reading.first().is_none_or(|file| file.id != id) {
            return;
        }
        if revision != self.context_revision {
            // Rebuild against the latest notes and files. Never restore a removed file
            // or bypass the combined document and notes size limit.
            return self.read_next_file(cx);
        }
        self.state.context_reading.remove(0);
        match result.and_then(|pending| pending.map(PendingImport::commit).transpose()) {
            Ok(Some(files)) => {
                self.state.context_files = files.into_iter()
                    .map(|f| ContextFile { id: f.id, name: f.name, size: f.size, added_at: f.added_at, available: f.available, error: f.error })
                    .collect();
            }
            Ok(None) => {}
            Err(e) => {
                self.state.context_reading.clear();
                self.notify_user(e, true, cx);
            }
        }
        self.read_next_file(cx);
        cx.notify();
    }
}
