//! Keeping a settings file in the order the user chose its contents.
//!
//! Each choice is written on a background thread, and the executor may
//! run two such writes at once, so an older choice could land after a
//! newer one. A [`Keeper`] lets one writer at a time own the file: the
//! choices made while it writes are folded into the latest, which is
//! written next.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// What is waiting to be written, and whether a [`Writer`] is at it.
#[derive(Debug, Default)]
struct Slot {
    latest: Option<String>,
    writing: bool,
}

fn lock(slot: &Mutex<Slot>) -> MutexGuard<'_, Slot> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Orders the writes of one settings file. Clones share the same order.
#[derive(Debug, Clone, Default)]
pub struct Keeper {
    slot: Arc<Mutex<Slot>>,
}

impl Keeper {
    /// Makes `text` the file's latest contents. Returns the [`Writer`] that
    /// must be run, off the UI thread, when none is running; otherwise the
    /// one running writes `text` after the write it is at.
    #[must_use = "the choice is not kept until the writer is run"]
    pub fn submit(&self, text: String) -> Option<Writer> {
        let mut slot = lock(&self.slot);
        slot.latest = Some(text);
        if slot.writing {
            return None;
        }
        slot.writing = true;
        Some(Writer {
            slot: Arc::clone(&self.slot),
        })
    }
}

/// The turn to write the file: it writes until nothing newer is waiting.
#[derive(Debug)]
#[must_use = "the choice is not kept until the writer is run"]
pub struct Writer {
    slot: Arc<Mutex<Slot>>,
}

impl Writer {
    /// Calls `write` with each text waiting, the last one being the
    /// latest choice, until none is left.
    ///
    /// # Errors
    ///
    /// The error of the last write, the one that decides what the file
    /// holds; an earlier write that failed and was followed by another is
    /// not reported.
    pub fn run(self, mut write: impl FnMut(&str) -> io::Result<()>) -> io::Result<()> {
        let mut outcome = Ok(());
        loop {
            let text = {
                let mut slot = lock(&self.slot);
                let Some(text) = slot.latest.take() else {
                    // Released with the lock held, so a choice made now
                    // starts a writer of its own instead of being lost.
                    slot.writing = false;
                    return outcome;
                };
                text
            };
            outcome = write(&text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure() -> io::Result<()> {
        Err(io::Error::other("disk full"))
    }

    #[test]
    fn a_choice_made_while_a_writer_waits_is_the_only_one_written() {
        let keeper = Keeper::default();
        let writer = keeper.submit("on".into());
        assert!(keeper.submit("off".into()).is_none());
        let mut written = Vec::new();
        let kept = writer.map(|writer| {
            writer.run(|text| {
                written.push(text.to_owned());
                Ok(())
            })
        });
        assert!(matches!(kept, Some(Ok(()))));
        assert_eq!(written, ["off"]);
    }

    #[test]
    fn a_choice_made_during_a_write_is_written_after_it() {
        let keeper = Keeper::default();
        let mut written = Vec::new();
        if let Some(writer) = keeper.submit("on".into()) {
            let outcome = writer.run(|text| {
                written.push(text.to_owned());
                if text == "on" {
                    assert!(keeper.submit("off".into()).is_none());
                }
                Ok(())
            });
            assert!(outcome.is_ok());
        }
        assert_eq!(written, ["on", "off"]);
    }

    #[test]
    fn a_finished_writer_leaves_the_next_choice_a_writer_of_its_own() {
        let keeper = Keeper::default();
        if let Some(writer) = keeper.submit("on".into()) {
            assert!(writer.run(|_| Ok(())).is_ok());
        }
        assert!(keeper.submit("off".into()).is_some());
    }

    #[test]
    fn only_the_last_write_decides_the_outcome() {
        let keeper = Keeper::default();
        let mut calls = 0;
        if let Some(writer) = keeper.submit("on".into()) {
            let outcome = writer.run(|text| {
                calls += 1;
                if text == "on" {
                    assert!(keeper.submit("off".into()).is_none());
                    failure()
                } else {
                    Ok(())
                }
            });
            assert!(outcome.is_ok());
        }
        assert_eq!(calls, 2);

        if let Some(writer) = keeper.submit("on".into()) {
            let outcome = writer.run(|text| {
                if text == "on" {
                    assert!(keeper.submit("off".into()).is_none());
                    Ok(())
                } else {
                    failure()
                }
            });
            assert!(outcome.is_err());
        }
    }
}
