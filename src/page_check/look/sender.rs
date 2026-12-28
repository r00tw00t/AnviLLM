//! Writes to the browser on a thread of its own. A browser that hangs doesn't read, and writing
//! would then wait forever, where neither the time limit nor stop is looked at.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::time::{Duration, Instant};

use super::session::Problem;

/// The largest file goes through in far less.
const MOST: Duration = Duration::from_secs(20);
const LOOK: Duration = Duration::from_millis(1);

pub struct Sender(SyncSender<Vec<u8>>);

impl Sender {
    pub fn new(mut to: impl Write + Send + 'static) -> Self {
        // One message waits at most, because some hold a large file.
        let (send, messages) = sync_channel::<Vec<u8>>(1);
        // It ends with the browser, or when nobody sends any more.
        std::thread::spawn(move || {
            for message in messages {
                if to.write_all(&message).and_then(|()| to.flush()).is_err() {
                    return;
                }
            }
        });
        Self(send)
    }

    /// Waits only while the browser doesn't take what came before. `what` is for `Problem::Slow`.
    pub fn send(&self, message: Vec<u8>, what: &str, stop: &AtomicBool) -> Result<(), Problem> {
        self.within(MOST, message, what, stop)
    }

    fn within(&self, most: Duration, mut message: Vec<u8>, what: &str, stop: &AtomicBool) -> Result<(), Problem> {
        let started = Instant::now();
        loop {
            match self.0.try_send(message) {
                Ok(()) => return Ok(()),
                Err(TrySendError::Disconnected(_)) => return Err(super::session::gone()),
                Err(TrySendError::Full(back)) => message = back,
            }
            if stop.load(Ordering::Relaxed) {
                return Err(Problem::Stopped);
            }
            if started.elapsed() >= most {
                return Err(Problem::Slow(what.to_owned()));
            }
            std::thread::sleep(LOOK);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    /// More than a pipe holds.
    fn large() -> Vec<u8> {
        vec![b'x'; 1 << 20]
    }

    #[test]
    fn a_browser_that_does_not_read_ends_nothing_but_the_check() {
        let (hears, to_browser) = std::io::pipe().unwrap();
        let sender = Sender::new(to_browser);
        let send = |stop| (0..3).map(|_| sender.within(Duration::from_millis(100), large(), "it", &AtomicBool::new(stop))).find(Result::is_err);
        assert_eq!(send(false), Some(Err(Problem::Slow("it".to_owned()))));
        assert_eq!(send(true), Some(Err(Problem::Stopped)));
        drop(hears);
        std::thread::sleep(Duration::from_millis(200));
        assert!(matches!(send(false), Some(Err(Problem::Other(_)))), "the browser has ended");
    }

    #[test]
    fn everything_arrives_in_order() {
        let (mut hears, to_browser) = std::io::pipe().unwrap();
        let sender = Sender::new(to_browser);
        let reading = std::thread::spawn(move || {
            let mut all = Vec::new();
            hears.read_to_end(&mut all).map(|_| all).unwrap()
        });
        for message in [large(), b"a".to_vec(), b"b".to_vec()] {
            sender.send(message, "it", &AtomicBool::new(false)).unwrap();
        }
        drop(sender);
        assert_eq!(reading.join().unwrap(), [&large()[..], b"ab"].concat());
    }
}
