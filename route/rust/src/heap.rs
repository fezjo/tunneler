use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Monotone integer priority queue. Dijkstra only pushes keys at or above the
/// last popped key, so the buckets by highest differing bit stay small and
/// every operation is amortized O(1).
#[derive(Clone)]
pub(crate) struct RadixHeap {
    buckets: [Vec<(u64, u32)>; 65],
    last: u64,
    len: usize,
}

impl Default for RadixHeap {
    /// Creates an empty radix heap.
    fn default() -> Self {
        RadixHeap::new()
    }
}

impl RadixHeap {
    /// Creates an empty radix heap.
    pub(crate) fn new() -> Self {
        RadixHeap {
            buckets: std::array::from_fn(|_| Vec::new()),
            last: 0,
            len: 0,
        }
    }

    /// Removes every entry and resets the monotone key floor.
    pub(crate) fn clear(&mut self) {
        for bucket in &mut self.buckets {
            bucket.clear();
        }
        self.last = 0;
        self.len = 0;
    }

    /// Inserts `value` under `key`, which must not be below the last popped key.
    pub(crate) fn push(&mut self, key: u64, value: u32) {
        debug_assert!(key >= self.last, "radix heap key went backwards");
        self.buckets[bucket(key, self.last)].push((key, value));
        self.len += 1;
    }

    /// Pops the smallest key, redistributing the chosen bucket when bucket zero is empty.
    pub(crate) fn pop(&mut self) -> Option<(u64, u32)> {
        if self.len == 0 {
            return None;
        }
        if self.buckets[0].is_empty() {
            let mut b = 1;
            while self.buckets[b].is_empty() {
                b += 1;
            }
            let last = self.buckets[b]
                .iter()
                .map(|&(key, _)| key)
                .min()
                .expect("non-empty bucket");
            self.last = last;
            let mut items = std::mem::take(&mut self.buckets[b]);
            for &(key, value) in &items {
                self.buckets[bucket(key, last)].push((key, value));
            }
            items.clear();
            self.buckets[b] = items;
        }
        let (key, value) = self.buckets[0].pop().expect("non-empty bucket");
        self.len -= 1;
        Some((key, value))
    }
}

/// Bucket index for `key` given the last popped key.
fn bucket(key: u64, last: u64) -> usize {
    if key == last {
        0
    } else {
        64 - (key ^ last).leading_zeros() as usize
    }
}

/// The priority queue for one search. A weight-1 A* pops nondecreasing keys, so
/// it uses the radix heap; a weighted A* can pop a lower key after a higher one
/// and needs a binary heap.
#[derive(Clone)]
pub(crate) enum Heap {
    Radix(Box<RadixHeap>),
    Binary(BinaryHeap<Reverse<(u64, u64, u32)>>),
}

impl Default for Heap {
    fn default() -> Heap {
        Heap::new(1)
    }
}

impl Heap {
    /// Creates the queue a search with the given heuristic weight needs.
    pub(crate) fn new(weight: u64) -> Heap {
        if weight == 1 {
            Heap::Radix(Box::default())
        } else {
            Heap::Binary(BinaryHeap::new())
        }
    }

    /// Removes every entry.
    pub(crate) fn clear(&mut self) {
        match self {
            Heap::Radix(heap) => heap.clear(),
            Heap::Binary(heap) => heap.clear(),
        }
    }

    /// Inserts a state under its priority; the cost breaks binary-heap ties.
    pub(crate) fn push(&mut self, key: u64, cost: u64, state: u32) {
        match self {
            Heap::Radix(heap) => heap.push(key, state),
            Heap::Binary(heap) => heap.push(Reverse((key, cost, state))),
        }
    }

    /// Pops the lowest-priority state.
    pub(crate) fn pop(&mut self) -> Option<(u64, u32)> {
        match self {
            Heap::Radix(heap) => heap.pop(),
            Heap::Binary(heap) => heap.pop().map(|Reverse((key, _, state))| (key, state)),
        }
    }
}
