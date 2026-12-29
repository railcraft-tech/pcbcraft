//! What a search goes on from next: the cheapest first.

/// Costs in the order from the least, for a search in which nothing new is
/// cheaper than what was taken last. Each cost is in a list by the highest bit
/// in which it differs from the last one taken, so most of them are never
/// compared. Of equal ones the newest comes first, which is the one that is
/// farthest on its way.
pub(super) struct Queue {
    last: u32,
    lists: [Vec<(u32, u32)>; 33],
}

impl Queue {
    pub fn new() -> Self {
        Self {
            last: 0,
            lists: std::array::from_fn(|_| Vec::new()),
        }
    }

    pub fn clear(&mut self) {
        self.last = 0;
        self.lists.iter_mut().for_each(Vec::clear);
    }

    #[inline]
    pub fn push(&mut self, cost: u32, what: u32) {
        let cost = cost.max(self.last);
        self.lists[self.list(cost)].push((cost, what));
    }

    #[inline]
    pub fn pop(&mut self) -> Option<(u32, u32)> {
        if self.lists[0].is_empty() {
            let next = self.lists.iter().position(|list| !list.is_empty())?;
            let mut open = std::mem::take(&mut self.lists[next]);
            self.last = open.iter().map(|own| own.0).min()?;
            for own in open.drain(..) {
                self.lists[self.list(own.0)].push(own);
            }
            // Its memory is used again.
            self.lists[next] = open;
        }
        self.lists[0].pop()
    }

    #[inline]
    fn list(&self, cost: u32) -> usize {
        (u32::BITS - (cost ^ self.last).leading_zeros()) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_comes_first_and_of_equal_ones_the_newest() {
        let mut queue = Queue::new();
        for (cost, what) in [(700, 1), (5, 2), (700, 3), (90, 4), (5, 5)] {
            queue.push(cost, what);
        }
        assert_eq!(queue.pop(), Some((5, 5)));
        assert_eq!(queue.pop(), Some((5, 2)));
        queue.push(90, 6);
        queue.push(6, 7);
        // Nothing is cheaper than what was taken last.
        assert_eq!(queue.pop(), Some((6, 7)));
        queue.push(1, 8);
        let rest: Vec<_> = std::iter::from_fn(|| queue.pop()).collect();
        assert_eq!(rest, [(6, 8), (90, 6), (90, 4), (700, 3), (700, 1)]);
    }

    #[test]
    fn many_costs_come_in_order() {
        let mut queue = Queue::new();
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 12
        };
        (0..500).for_each(|what| queue.push(next(), what));
        let (mut last, mut count) = (0, 0);
        while let Some((cost, _)) = queue.pop() {
            assert!(cost >= last);
            (last, count) = (cost, count + 1);
            if count % 3 == 0 && count < 900 {
                queue.push(cost + next() % 1000, 0);
            }
        }
        assert!(count > 600, "{count}");
    }
}
