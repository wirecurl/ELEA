//! Helpers shared by the tests that open a library.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use elea_library::{Event, Library, Paths, Queue, Secrets};

#[derive(Debug, Default, Clone)]
pub struct MemorySecrets(pub Arc<Mutex<HashMap<String, String>>>);

impl Secrets for MemorySecrets {
    fn load(&self, account: &str) -> elea_library::Result<Option<String>> {
        Ok(self.0.lock().expect("lock").get(account).cloned())
    }
    fn save(&self, account: &str, secret: &str) -> elea_library::Result<()> {
        self.0.lock().expect("lock").insert(account.to_owned(), secret.to_owned());
        Ok(())
    }
    fn delete(&self, account: &str) -> elea_library::Result<()> {
        self.0.lock().expect("lock").remove(account);
        Ok(())
    }
}

pub fn open(paths: &Paths, secrets: &MemorySecrets) -> (Library, Receiver<Event>) {
    let (sender, receiver) = channel();
    let sender = Mutex::new(sender);
    let library = Library::open(
        paths.clone(),
        Box::new(secrets.clone()),
        Box::new(move |event| {
            let _ = sender.lock().expect("lock").send(event);
        }),
    )
    .expect("open");
    (library, receiver)
}

pub fn wait_for(receiver: &Receiver<Event>, wanted: impl Fn(&Event) -> bool) -> Event {
    loop {
        let event = receiver.recv_timeout(Duration::from_secs(10)).expect("event in time");
        if wanted(&event) {
            return event;
        }
    }
}

pub fn paths(directory: &tempfile::TempDir) -> Paths {
    Paths { data: directory.path().join("data"), cache: directory.path().join("cache") }
}

/// Waits until the queue is as wanted, after each change of it.
pub fn wait_for_queue(library: &Library, events: &Receiver<Event>, wanted: impl Fn(&Queue) -> bool) {
    loop {
        if wanted(&library.queue().expect("queue")) {
            return;
        }
        wait_for(events, |event| *event == Event::QueueChanged);
    }
}
