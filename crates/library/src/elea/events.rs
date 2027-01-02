//! Following the server's change events: each one says that something the user sees changed, and the library syncs.

use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use super::{Client, Error};

/// The longest wait before connecting again.
const MAX_DELAY: Duration = Duration::from_secs(300);

/// A stream that stayed open this long worked, so the next connection waits no longer than after the first failure.
const HEALTHY: Duration = Duration::from_secs(60);

/// The longest line the stream may send; the server's are a few dozen bytes.
const MAX_LINE: usize = 64 * 1024;

/// How long to wait after a change before the next one is told, at first and at most.
const PACE: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(15));

/// Calls `changed` after change events, at once when things were quiet and ever less often while they keep coming: an
/// upload of many photos tells of each. Calls `lost` whenever changes may come that nobody tells of. Returns once the
/// server signed the device out.
pub(crate) async fn follow_paced(client: &Client, changed: impl Fn(), lost: impl Fn()) {
    let (told, heard) = watch::channel(());
    let tell = || {
        told.send_replace(());
    };
    tokio::select! {
        () = follow(client, tell, lost) => {}
        () = pace(heard, changed) => {}
    }
}

/// Calls `changed` for the changes until their sender is gone, several at once where they come faster than it goes on.
async fn pace(mut heard: watch::Receiver<()>, changed: impl Fn()) {
    let (first, longest) = PACE;
    let mut wait = first;
    loop {
        let idle = Instant::now();
        if heard.changed().await.is_err() {
            return;
        }
        if idle.elapsed() >= longest {
            wait = first;
        }
        changed();
        tokio::time::sleep(wait).await;
        wait = longest.min(wait * 2);
    }
}

/// Calls `changed` for every change event, reconnecting with growing delays while the stream fails or ends, as the
/// server ends each after a while, and calls `lost` each time it does. Returns once the server signed the device out.
async fn follow(client: &Client, changed: impl Fn(), lost: impl Fn()) {
    let mut failures = 0_u32;
    loop {
        let opened = Instant::now();
        match client.events().await {
            Ok(mut response) => {
                let mut stream = EventStream::default();
                while let Ok(Some(chunk)) = response.chunk().await {
                    match stream.feed(&chunk) {
                        Ok(events) => (0..events).for_each(|_| changed()),
                        Err(TooLong) => break,
                    }
                }
            }
            Err(Error::SignedOut) => return,
            Err(_) => {}
        }
        lost();
        if opened.elapsed() >= HEALTHY {
            failures = 0;
        }
        failures = failures.saturating_add(1);
        tokio::time::sleep(MAX_DELAY.min(Duration::from_secs(1 << failures.min(9)))).await;
    }
}

/// The stream sent a line longer than any it should.
#[derive(Debug, PartialEq, Eq)]
struct TooLong;

/// Reads server-sent events from the bytes as they arrive and counts the `change` events among them.
#[derive(Debug, Default)]
struct EventStream {
    line: Vec<u8>,
    event: Vec<u8>,
    has_data: bool,
}

impl EventStream {
    /// Takes the next bytes of the stream and returns how many `change` events they completed.
    fn feed(&mut self, bytes: &[u8]) -> Result<usize, TooLong> {
        let mut completed = 0;
        for &byte in bytes {
            if byte != b'\n' {
                if self.line.len() == MAX_LINE {
                    return Err(TooLong);
                }
                self.line.push(byte);
                continue;
            }
            let line = std::mem::take(&mut self.line);
            let line = line.strip_suffix(b"\r").unwrap_or(&line);
            if line.is_empty() {
                // An event is dispatched at the blank line after it, and only when it carried data.
                if std::mem::take(&mut self.has_data) && std::mem::take(&mut self.event) == b"change" {
                    completed += 1;
                }
                self.event.clear();
            } else if let Some(name) = line.strip_prefix(b"event:") {
                self.event = name.strip_prefix(b" ").unwrap_or(name).to_vec();
            } else if line.starts_with(b"data:") {
                self.has_data = true;
            }
        }
        Ok(completed)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// When `changed` is called, in milliseconds, for changes at these times.
    async fn paced(changes: impl IntoIterator<Item = u64>) -> Vec<u128> {
        let began = Instant::now();
        let (told, heard) = watch::channel(());
        let calls = RefCell::new(Vec::new());
        tokio::join!(
            async move {
                for change in changes {
                    tokio::time::sleep_until(began + Duration::from_millis(change)).await;
                    told.send_replace(());
                }
            },
            pace(heard, || calls.borrow_mut().push(began.elapsed().as_millis())),
        );
        calls.into_inner()
    }

    #[tokio::test(start_paused = true)]
    async fn tells_of_a_single_change_at_once() {
        assert_eq!(paced([500]).await, [500]);
        assert_eq!(paced([]).await, []);
    }

    #[tokio::test(start_paused = true)]
    async fn tells_less_often_the_longer_changes_keep_coming() {
        let changes = (0..60_000).step_by(100);
        assert_eq!(paced(changes).await, [0, 1000, 3000, 7000, 15_000, 30_000, 45_000, 60_000]);
    }

    #[tokio::test(start_paused = true)]
    async fn leaves_out_no_last_change() {
        assert_eq!(paced([0, 10, 20]).await, [0, 1000]);
    }

    #[tokio::test(start_paused = true)]
    async fn is_quick_again_after_a_quiet_time() {
        let changes = (0..8000).step_by(100).chain([50_000, 50_500]);
        assert_eq!(paced(changes).await, [0, 1000, 3000, 7000, 15_000, 50_000, 51_000]);
    }

    #[test]
    fn counts_change_events_split_anywhere() {
        let text = b": keep-alive\n\nevent: change\ndata: {\"seq\":4}\n\nevent: change\r\ndata: {\"seq\":5}\r\n\r\n";
        for split in 0..text.len() {
            let mut stream = EventStream::default();
            let first = stream.feed(&text[..split]).expect("first part");
            let second = stream.feed(&text[split..]).expect("second part");
            assert_eq!(first + second, 2, "split at {split}");
        }
    }

    #[test]
    fn ignores_comments_other_events_and_events_without_data() {
        let mut stream = EventStream::default();
        assert_eq!(stream.feed(b": hello\n\nevent: other\ndata: 1\n\nevent: change\n\ndata: 2\n\n"), Ok(0));
        assert_eq!(stream.feed(b"event: change\ndata: 3\n"), Ok(0), "not complete before the blank line");
        assert_eq!(stream.feed(b"\n"), Ok(1));
    }

    #[test]
    fn refuses_a_line_without_end() {
        let mut stream = EventStream::default();
        assert_eq!(stream.feed(&vec![b'x'; MAX_LINE + 1]), Err(TooLong));
    }
}
