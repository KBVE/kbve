//! Work done off the frame on the async compute pool, and taken back on it
//! once finished, without waiting.

use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};

/// One piece of work at a time, or none.
pub struct Offload<T>(Option<Task<T>>);

impl<T> Default for Offload<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Send + 'static> Offload<T> {
    pub fn started(work: impl FnOnce() -> T + Send + 'static) -> Self {
        let mut offload = Self::default();
        offload.start(work);
        offload
    }

    /// Starts `work`, dropping (and so cancelling) any still running.
    pub fn start(&mut self, work: impl FnOnce() -> T + Send + 'static) {
        self.0 = Some(AsyncComputeTaskPool::get().spawn(async move { work() }));
    }

    pub fn busy(&self) -> bool {
        self.0.is_some()
    }

    /// Drops (and so cancels) the work.
    pub fn cancel(&mut self) {
        self.0 = None;
    }

    /// What the work made, the first time it is asked after it finishes.
    pub fn done(&mut self) -> Option<T> {
        let made = block_on(poll_once(self.0.as_mut()?))?;
        self.0 = None;
        Some(made)
    }
}

/// Many pieces of work at once, each taken back as it finishes.
pub struct Offloads<T>(Vec<Task<T>>);

impl<T> Default for Offloads<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: Send + 'static> Offloads<T> {
    pub fn start(&mut self, work: impl FnOnce() -> T + Send + 'static) {
        self.0
            .push(AsyncComputeTaskPool::get().spawn(async move { work() }));
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Drops (and so cancels) all of it.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// What has finished since last asked, in no particular order.
    pub fn done(&mut self) -> Vec<T> {
        let mut made = Vec::new();
        self.0.retain_mut(|task| match block_on(poll_once(task)) {
            Some(it) => {
                made.push(it);
                false
            }
            None => true,
        });
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::TaskPool;

    fn until<T>(mut ready: impl FnMut() -> Option<T>) -> T {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        for _ in 0..10_000 {
            if let Some(it) = ready() {
                return it;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the work never finished");
    }

    #[test]
    fn one_piece_of_work_is_taken_back_once() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let mut one = Offload::started(|| 6 * 7);
        assert!(one.busy());
        assert_eq!(until(|| one.done()), 42);
        assert!(!one.busy());
        assert_eq!(one.done(), None);
    }

    #[test]
    fn many_pieces_of_work_all_come_back() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let mut many = Offloads::default();
        for n in 0..8 {
            many.start(move || n);
        }
        let mut got = Vec::new();
        until(|| {
            got.extend(many.done());
            (got.len() == 8).then_some(())
        });
        got.sort();
        assert_eq!(got, (0..8).collect::<Vec<_>>());
        assert!(many.is_empty());
    }
}
