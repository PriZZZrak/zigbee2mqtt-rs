//! What happens later, in order: by time, and in the order it was scheduled for one moment.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

use tokio::time::Instant;

struct Entry<T> {
    at: Instant,
    sequence: u64,
    what: T,
}

impl<T> PartialEq for Entry<T> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl<T> Eq for Entry<T> {}

impl<T> PartialOrd for Entry<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for Entry<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.at, self.sequence).cmp(&(other.at, other.sequence))
    }
}

pub(crate) struct Queue<T> {
    entries: BinaryHeap<Reverse<Entry<T>>>,
    sequence: u64,
}

impl<T> Queue<T> {
    pub fn new() -> Self {
        Queue {
            entries: BinaryHeap::new(),
            sequence: 0,
        }
    }

    pub fn push(&mut self, at: Instant, what: T) {
        self.sequence += 1;
        let sequence = self.sequence;
        self.entries.push(Reverse(Entry { at, sequence, what }));
    }

    pub fn pop_due(&mut self, now: Instant) -> Option<T> {
        if self.next_at()? > now {
            return None;
        }
        self.entries.pop().map(|Reverse(e)| e.what)
    }

    pub fn next_at(&self) -> Option<Instant> {
        self.entries.peek().map(|Reverse(e)| e.at)
    }

    pub fn retain(&mut self, keep: impl Fn(&T) -> bool) {
        self.entries.retain(|Reverse(e)| keep(&e.what));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn entries_come_out_by_time_then_in_order() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut q = Queue::new();
        q.push(at(5), "late");
        q.push(at(1), "first");
        q.push(at(1), "second");
        assert_eq!(q.pop_due(start), None);
        assert_eq!(q.next_at(), Some(at(1)));
        assert_eq!(q.pop_due(at(1)), Some("first"));
        assert_eq!(q.pop_due(at(1)), Some("second"));
        assert_eq!(q.pop_due(at(1)), None);
        assert_eq!(q.pop_due(at(9)), Some("late"));
    }
}
