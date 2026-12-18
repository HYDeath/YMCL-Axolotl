//! Keeps at most one interactive sign-in waiting for the user at a time.

use std::sync::Mutex;

use tokio_util::sync::{CancellationToken, DropGuard};

struct WaitingAttempt {
    id: u64,
    cancel: CancellationToken,
    ended: CancellationToken,
}

struct AttemptSlot {
    last_id: u64,
    waiting: Option<WaitingAttempt>,
}

/// Holds the sign-in that is currently waiting for the user, if any.
pub struct LoginAttempts {
    slot: Mutex<AttemptSlot>,
}

impl LoginAttempts {
    pub const fn new() -> Self {
        Self {
            slot: Mutex::new(AttemptSlot {
                last_id: 0,
                waiting: None,
            }),
        }
    }

    /// Starts a new attempt. An attempt that is still waiting is cancelled, and
    /// this resolves only once it has released its window and callback port.
    pub async fn begin(&self) -> LoginAttempt<'_> {
        let cancel = CancellationToken::new();
        let ended = CancellationToken::new();
        let (attempt, previous) = {
            let mut slot = self.slot.lock().unwrap();
            slot.last_id += 1;
            let id = slot.last_id;
            let previous = slot.waiting.replace(WaitingAttempt {
                id,
                cancel: cancel.clone(),
                ended: ended.clone(),
            });
            let attempt = LoginAttempt {
                attempts: self,
                id,
                cancel,
                _ended: ended.drop_guard(),
            };
            (attempt, previous)
        };
        if let Some(previous) = previous {
            previous.cancel.cancel();
            previous.ended.cancelled().await;
        }
        attempt
    }

    /// Cancels the waiting attempt and resolves once it has released its
    /// resources. Returns `false` when nothing is waiting any more, including
    /// when the user's sign-in has already been accepted and is being finished.
    pub async fn cancel(&self) -> bool {
        let waiting = self.slot.lock().unwrap().waiting.take();
        let Some(waiting) = waiting else {
            return false;
        };
        waiting.cancel.cancel();
        waiting.ended.cancelled().await;
        true
    }

    fn release(&self, id: u64) -> bool {
        let mut slot = self.slot.lock().unwrap();
        if slot.waiting.as_ref().is_some_and(|it| it.id == id) {
            slot.waiting = None;
            true
        } else {
            false
        }
    }
}

/// One sign-in waiting for the user. Dropping it tells whoever cancelled it
/// that its resources are free, so it must outlive them.
pub struct LoginAttempt<'a> {
    attempts: &'a LoginAttempts,
    id: u64,
    cancel: CancellationToken,
    _ended: DropGuard,
}

impl LoginAttempt<'_> {
    pub fn cancellation(&self) -> &CancellationToken {
        &self.cancel
    }

    /// Ends the waiting phase because the user has signed in. Returns `false`
    /// when the attempt was cancelled first and its result must be discarded.
    pub fn accept(self) -> bool {
        self.attempts.release(self.id)
    }
}

impl Drop for LoginAttempt<'_> {
    fn drop(&mut self) {
        self.attempts.release(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancelling_waits_until_the_attempt_has_ended() {
        let attempts = LoginAttempts::new();
        let attempt = attempts.begin().await;
        let token = attempt.cancellation().clone();

        let (cancelled, ()) = tokio::join!(attempts.cancel(), async {
            token.cancelled().await;
            assert!(!attempt.accept());
        });

        assert!(cancelled);
        assert!(!attempts.cancel().await);
    }

    #[tokio::test]
    async fn a_new_attempt_replaces_the_waiting_one() {
        let attempts = LoginAttempts::new();
        let first = attempts.begin().await;
        let first_token = first.cancellation().clone();

        let (second, ()) = tokio::join!(attempts.begin(), async {
            first_token.cancelled().await;
            drop(first);
        });

        assert!(!second.cancellation().is_cancelled());
        assert!(second.accept());
    }

    #[tokio::test]
    async fn an_accepted_attempt_can_no_longer_be_cancelled() {
        let attempts = LoginAttempts::new();
        let attempt = attempts.begin().await;

        assert!(attempt.accept());
        assert!(!attempts.cancel().await);
    }
}
