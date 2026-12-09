//! A ready-made, thread-safe command queue.

use crate::{CommandReceiver, CommandSender};
use core::convert::Infallible;
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// An unbounded first-in, first-out queue for any command type.
///
/// Implements [`CommandSender`] and [`CommandReceiver`] for every `C`, so it serves as the
/// command queue of any generated world: `CommandQueue<WorldCommand<U>>` carries spawn, despawn
/// and user commands alike. For a world without user commands, use
/// `CommandQueue<WorldCommand<core::convert::Infallible>>`.
///
/// The queue is [`Send`] and [`Sync`] whenever `C` is [`Send`], as the parallel phase runners
/// require. Every command sent is kept until it is received; nothing is dropped.
///
/// # Errors
///
/// Neither sending nor receiving can fail, so both use [`Infallible`] as their error. The lock
/// is only held to push or pop one command and never while user code runs, so a poisoned lock
/// can't hold a half-modified queue; the queue recovers from poisoning and keeps working.
///
/// # Examples
///
/// ```
/// use sillyecs::{CommandQueue, CommandReceiver, CommandSender};
///
/// let queue = CommandQueue::new();
/// queue.send(1).unwrap();
/// queue.send(2).unwrap();
///
/// assert_eq!(queue.recv().unwrap(), Some(1));
/// assert_eq!(queue.recv().unwrap(), Some(2));
/// assert_eq!(queue.recv().unwrap(), None);
/// ```
#[derive(Debug)]
pub struct CommandQueue<C> {
    /// The queued commands, oldest first.
    commands: Mutex<VecDeque<C>>,
}

impl<C> CommandQueue<C> {
    /// Creates an empty queue.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            commands: Mutex::new(VecDeque::new()),
        }
    }

    /// Locks the queue, recovering from poisoning (see the type's `# Errors` docs).
    fn lock(&self) -> MutexGuard<'_, VecDeque<C>> {
        self.commands.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Hand-written, as deriving would require `C: Default`, which `WorldCommand` doesn't implement.
impl<C> Default for CommandQueue<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C> CommandSender for CommandQueue<C> {
    type Command = C;
    type Error = Infallible;

    /// Appends a command to the end of the queue. Never blocks for longer than the lock is held.
    fn send(&self, command: C) -> Result<(), Self::Error> {
        self.lock().push_back(command);
        Ok(())
    }
}

impl<C> CommandReceiver for CommandQueue<C> {
    type Command = C;
    type Error = Infallible;

    /// Takes the oldest command, or returns `Ok(None)` if the queue is empty.
    fn recv(&self) -> Result<Option<C>, Self::Error> {
        Ok(self.lock().pop_front())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compile-time check that the queue satisfies the parallel runners' `Send + Sync` bounds.
    const _: () = {
        /// Accepts only `Send + Sync` types.
        const fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<CommandQueue<Box<u32>>>();
    };

    /// Drains the queue into a vector.
    fn drain<C>(queue: &CommandQueue<C>) -> Vec<C> {
        core::iter::from_fn(|| queue.recv().unwrap()).collect()
    }

    #[test]
    fn empty_queue_receives_none() {
        let queue = CommandQueue::<u32>::default();
        assert_eq!(queue.recv().unwrap(), None);
    }

    #[test]
    fn commands_arrive_in_order() {
        let queue = CommandQueue::new();
        for i in 0..5 {
            queue.send(i).unwrap();
        }

        assert_eq!(drain(&queue), vec![0, 1, 2, 3, 4]);
        assert_eq!(queue.recv().unwrap(), None);
    }

    #[test]
    fn sends_from_many_threads_all_arrive() {
        let queue = CommandQueue::new();
        std::thread::scope(|scope| {
            for thread in 0..4 {
                let queue = &queue;
                scope.spawn(move || {
                    for i in 0..100 {
                        queue.send(thread * 100 + i).unwrap();
                    }
                });
            }
        });

        let mut received = drain(&queue);
        received.sort_unstable();
        assert_eq!(received, (0..400).collect::<Vec<_>>());
    }

    #[test]
    fn poisoned_queue_keeps_working() {
        let queue = CommandQueue::new();
        queue.send(1).unwrap();
        let _ = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _guard = queue.commands.lock().unwrap();
                    panic!("poison the lock");
                })
                .join()
        });
        assert!(queue.commands.is_poisoned());

        queue.send(2).unwrap();
        assert_eq!(drain(&queue), vec![1, 2]);
    }
}
