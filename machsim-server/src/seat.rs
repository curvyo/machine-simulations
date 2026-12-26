//! The server's single seat: which client is connected, and whether it has already hung up.

use std::os::unix::net::UnixStream;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use rustix::net::{RecvFlags, recv};

/// The longest a client that finds the seat taken by one that has already gone waits for the seat to be freed: the
/// session of the gone client ends as soon as its thread runs, so this is a backstop for a session that is stuck.
const FREE_WITHIN: Duration = Duration::from_secs(5);

/// One client at a time (spec b9zd criterion 11). The seat holds a handle on the connected client's socket.
pub struct Seat {
    taken: Mutex<Option<UnixStream>>,
    freed: Condvar,
}

impl Seat {
    pub fn new() -> Seat {
        Seat {
            taken: Mutex::new(None),
            freed: Condvar::new(),
        }
    }

    /// Whether a client sits here.
    pub fn is_taken(&self) -> bool {
        self.lock().is_some()
    }

    /// Takes the seat for `client` (a handle on its socket); `false` when another client is still connected.
    ///
    /// A client that has hung up but whose session has not noticed yet (its thread has not run since) does not count: the
    /// new client waits until that session has ended instead of being told `busy`. The test of "has hung up" is made on
    /// the socket itself, so it does not depend on which thread ran first.
    pub fn take(&self, client: &UnixStream) -> bool {
        let mut taken = self.lock();
        if taken.as_ref().is_some_and(hung_up) {
            taken = self
                .freed
                .wait_timeout_while(taken, FREE_WITHIN, |seat| seat.is_some())
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        if taken.is_some() {
            return false;
        }
        match client.try_clone() {
            Ok(handle) => {
                *taken = Some(handle);
                true
            }
            Err(_) => false,
        }
    }

    /// Frees the seat when the client's session has ended.
    pub fn leave(&self) {
        *self.lock() = None;
        self.freed.notify_all();
    }

    fn lock(&self) -> MutexGuard<'_, Option<UnixStream>> {
        self.taken
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Whether the peer of `socket` has closed its end and nothing it sent is left unread (a peek of the kernel's queue).
fn hung_up(socket: &UnixStream) -> bool {
    let mut byte = [0_u8; 1];
    matches!(
        recv(socket, &mut byte, RecvFlags::PEEK | RecvFlags::DONTWAIT),
        Ok((_, 0))
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn a_second_client_is_refused_while_the_first_is_connected() {
        let seat = Seat::new();
        let (first, _peer) = UnixStream::pair().unwrap();
        let (second, _other) = UnixStream::pair().unwrap();
        assert!(seat.take(&first));
        assert!(seat.is_taken());
        let asked = Instant::now();
        assert!(!seat.take(&second));
        assert!(
            asked.elapsed() < Duration::from_secs(1),
            "no wait for a client that is still there"
        );
    }

    #[test]
    fn a_client_that_has_hung_up_gives_the_seat_up_as_soon_as_its_session_ends() {
        let seat = Arc::new(Seat::new());
        let (first, peer) = UnixStream::pair().unwrap();
        let (second, _other) = UnixStream::pair().unwrap();
        assert!(seat.take(&first));
        drop(peer);
        // The session of the first client has not run yet: it ends only after the second client has asked.
        let leaving = Arc::clone(&seat);
        let session = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            leaving.leave();
        });
        assert!(
            seat.take(&second),
            "the seat of a client that has gone is free"
        );
        session.join().unwrap();
        assert!(seat.is_taken());
    }
}
