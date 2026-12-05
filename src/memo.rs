//! A bounded in-process LRU of encoded matrices for public payloads. The caller decides what
//! may enter it: secret and personal payloads never do, so a long-running worker never holds
//! their data. Keys are SHA-256 digests of the data and the resolved options.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::encoder::QrMatrix;

#[derive(Default)]
struct Entries {
    matrices: HashMap<String, Arc<QrMatrix>>,
    order: VecDeque<String>,
}

static MEMO: LazyLock<Mutex<Entries>> = LazyLock::new(Mutex::default);

fn entries() -> std::sync::MutexGuard<'static, Entries> {
    MEMO.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The memoised matrix under `key`, or `encode`'s, kept when it succeeds.
pub(crate) fn remember<E>(
    key: &str,
    capacity: usize,
    encode: impl FnOnce() -> Result<QrMatrix, E>,
) -> Result<Arc<QrMatrix>, E> {
    if capacity == 0 {
        return encode().map(Arc::new);
    }
    {
        let mut entries = entries();
        if let Some(matrix) = entries.matrices.get(key).cloned() {
            entries.order.retain(|existing| existing != key);
            entries.order.push_back(key.to_owned());
            return Ok(matrix);
        }
    }
    // Encode outside the lock: a slow symbol never blocks other tasks.
    let matrix = Arc::new(encode()?);
    let mut entries = entries();
    if entries.matrices.insert(key.to_owned(), Arc::clone(&matrix)).is_none() {
        entries.order.push_back(key.to_owned());
    }
    while entries.order.len() > capacity {
        if let Some(oldest) = entries.order.pop_front() {
            entries.matrices.remove(&oldest);
        }
    }
    Ok(matrix)
}

/// How many matrices are kept.
pub fn count() -> usize {
    entries().matrices.len()
}

/// Forgets every matrix.
pub fn flush() {
    let mut entries = entries();
    entries.matrices.clear();
    entries.order.clear();
}
