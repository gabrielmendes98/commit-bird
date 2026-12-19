//! Adds files to the context library without stopping the window: each is read on a thread of its
//! own, one after the other, and taken in on the main thread when it is done.
//!
//! What is in the library is written by the main thread only, so a file that is removed while
//! another one is read stays removed.
use std::path::PathBuf;

use copilot_core::context::{Document, document_key, document_name};
use gpui_kit::*;

use crate::controller::{Store, StoreEvent};
use crate::model::ReadingFile;

/// Documents nest, and what reads them calls itself for every level.
const STACK: usize = 16 << 20;

impl Store {
    /// Adds files in this order. Those that are in the library, or on their way, are left out.
    pub fn add_files(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.state.stealth {
            return self.notify_user("Turn off stealth mode before importing documents.", true, cx);
        }
        let Some(library) = self.services.as_ref().map(|s| &s.context) else { return };
        let waiting = !self.state.context_reading.is_empty();
        for key in paths.iter().map(|path| document_key(path)) {
            match library.has(&key) {
                Ok(true) => {}
                Ok(false) if self.state.context_reading.iter().any(|file| file.key == key) => {}
                Ok(false) => {
                    self.files_seen += 1;
                    self.state.context_reading.push(ReadingFile { id: self.files_seen, name: document_name(&key), key });
                }
                Err(e) => {
                    self.notify_user(e, true, cx);
                    break;
                }
            }
        }
        if !waiting {
            self.read_next_file(cx);
        }
        cx.notify();
    }

    /// Does not add this one. What it was read for is thrown away.
    pub fn stop_reading(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(at) = self.state.context_reading.iter().position(|file| file.id == id) else { return };
        self.state.context_reading.remove(at);
        // The first one is being read; its thread cannot be stopped, but nothing waits for it.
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
        let (done, read) = async_channel::bounded(1);
        let path = key.clone();
        // The sender is dropped when the thread cannot start or does not get to its end.
        let _ = std::thread::Builder::new().name("read-document".into()).stack_size(STACK).spawn(move || drop(done.send_blocking(Document::read(&path))));
        cx.spawn(async move |this, cx| {
            let document = read.recv().await.unwrap_or_else(|_| Document::failed(&key, "Could not read this document."));
            let _ = this.update(cx, |store, cx| store.file_was_read(id, document, cx));
        })
        .detach();
    }

    fn file_was_read(&mut self, id: u64, document: Document, cx: &mut Context<Self>) {
        if self.state.context_reading.first().is_none_or(|file| file.id != id) {
            return;
        }
        self.state.context_reading.remove(0);
        if let Some(Err(e)) = self.services.as_ref().map(|s| s.context.add(document)) {
            // The library cannot be written, so the others would not get in either.
            self.state.context_reading.clear();
            self.notify_user(e, true, cx);
        }
        self.refresh_from_services();
        self.read_next_file(cx);
        cx.notify();
    }
}
