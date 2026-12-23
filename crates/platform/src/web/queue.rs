//! Lets those who want the same thing have it one after the other, in the order in which they asked.

use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
};

#[derive(Clone, Default)]
pub(super) struct Queue(Arc<Shared>);

#[derive(Default)]
struct Shared {
    waiting: Mutex<Waiting>,
    moved: Condvar,
}

#[derive(Default)]
struct Waiting {
    /// The first one has its turn.
    numbers: VecDeque<u64>,
    last: u64,
}

/// A place in the queue. Whoever comes next has their turn when it is dropped.
pub(super) struct Place {
    number: u64,
    queue: Queue,
}

impl Queue {
    pub fn join(&self) -> Place {
        let mut waiting = self.waiting();
        waiting.last += 1;
        let number = waiting.last;
        waiting.numbers.push_back(number);
        drop(waiting);
        Place {
            number,
            queue: self.clone(),
        }
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        // No panic can leave the numbers half done.
        let waiting = self.0.waiting.lock();
        waiting.unwrap_or_else(PoisonError::into_inner)
    }
}

impl Place {
    /// Comes back when it is this one's turn.
    pub fn wait(&self) {
        let mut waiting = self.queue.waiting();
        while waiting.numbers.front() != Some(&self.number) {
            let more = self.queue.0.moved.wait(waiting);
            waiting = more.unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut waiting = self.queue.waiting();
        waiting.numbers.retain(|number| *number != self.number);
        self.queue.0.moved.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, thread, time::Duration};

    use super::*;

    #[test]
    fn everybody_has_their_turn_in_the_order_in_which_they_came() {
        let queue = Queue::default();
        let first = queue.join();
        first.wait();
        let (tell, heard) = channel();
        let mut places: Vec<_> = (0..20).map(|i| (i, queue.join())).collect();
        // One that has gone away holds nobody up.
        drop(places.remove(7));
        // The last one begins to wait first.
        let threads: Vec<_> = places
            .into_iter()
            .rev()
            .map(|(i, place)| {
                let tell = tell.clone();
                thread::spawn(move || {
                    place.wait();
                    tell.send(i).unwrap();
                })
            })
            .collect();
        assert!(heard.recv_timeout(Duration::from_millis(50)).is_err());
        drop(first);
        for thread in threads {
            thread.join().unwrap();
        }
        let order: Vec<_> = heard.try_iter().collect();
        let expected: Vec<_> = (0..20).filter(|i| *i != 7).collect();
        assert_eq!(order, expected);
    }
}
