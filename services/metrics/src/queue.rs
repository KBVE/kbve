//! The queue between ingest and a flusher, bounded in rows and in bytes.

use std::ops::Deref;
use std::sync::Arc;

use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};

/// A serialized row, holding its share of the queue's bytes until it is dropped: a row the flusher
/// is still retrying counts as much as one still queued.
pub struct Row {
    line: String,
    _bytes: OwnedSemaphorePermit,
}

impl Deref for Row {
    type Target = str;

    fn deref(&self) -> &str {
        &self.line
    }
}

pub struct RowSender {
    tx: mpsc::Sender<Row>,
    bytes: Arc<Semaphore>,
}

impl RowSender {
    /// Never waits. False when the queue is full or closed, and the row is gone.
    pub fn try_send(&self, line: String) -> bool {
        // Capacity, not length: serializing can leave a buffer twice its contents.
        let Ok(size) = u32::try_from(line.capacity()) else {
            return false;
        };
        let Ok(permit) = self.bytes.clone().try_acquire_many_owned(size) else {
            return false;
        };
        self.tx
            .try_send(Row {
                line,
                _bytes: permit,
            })
            .is_ok()
    }
}

pub fn queue(rows: usize, bytes: usize) -> (RowSender, mpsc::Receiver<Row>) {
    let (tx, rx) = mpsc::channel(rows);
    let bytes = Arc::new(Semaphore::new(bytes.min(Semaphore::MAX_PERMITS)));
    (RowSender { tx, bytes }, rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queue_is_full_by_bytes_before_it_is_full_by_rows() {
        let (tx, mut rx) = queue(100, 10);
        assert!(tx.try_send("a".repeat(6)));
        assert!(!tx.try_send("b".repeat(6)), "over the byte bound");
        let held = rx.try_recv().unwrap();
        assert!(
            !tx.try_send("c".repeat(6)),
            "a row the flusher still holds is still in memory"
        );
        drop(held);
        assert!(tx.try_send("d".repeat(6)));
    }

    #[test]
    fn a_queue_is_full_by_rows_too() {
        let (tx, _rx) = queue(1, 100);
        assert!(tx.try_send("a".to_string()));
        assert!(!tx.try_send("b".to_string()));
    }
}
