//! Many questions at once, each on a processor of its own.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

pub(crate) fn processors() -> usize {
    thread::available_parallelism().map_or(1, |own| own.get())
}

/// The answers in the order of the questions.
pub(crate) fn side_by_side<T: Sync, A: Send>(
    questions: &[T],
    workers: usize,
    answer: impl Fn(&T) -> A + Sync,
) -> Vec<A> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut own = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(question) = questions.get(index) else {
                return own;
            };
            own.push((index, answer(question)));
        }
    };
    let mut found: Vec<(usize, A)> = thread::scope(|scope| {
        let workers = (0..workers.min(questions.len())).map(|_| scope.spawn(work));
        let workers: Vec<_> = workers.collect();
        let found = workers.into_iter();
        found
            .flat_map(|worker| worker.join().expect("no worker panics"))
            .collect()
    });
    found.sort_by_key(|(index, _)| *index);
    found.into_iter().map(|(_, own)| own).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_come_in_the_order_of_the_questions() {
        let questions: Vec<u64> = (0..50).collect();
        let answers = side_by_side(&questions, 4, |own| {
            thread::sleep(std::time::Duration::from_micros(500 - own * 10));
            own * 2
        });
        assert!(answers.iter().zip(&questions).all(|(a, q)| *a == q * 2));
        assert!(side_by_side(&[] as &[u64], 4, |own| *own).is_empty());
    }
}
