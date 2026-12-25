//! Panic-safe synchronization helpers for embedded `panic = "abort"` runtime.

use std::sync::{Mutex, MutexGuard};

/// Acquires a mutex lock, recovering the inner state if a previous holder panicked
/// instead of aborting the entire `jarvisd` daemon.
pub fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        log::warn!("mutex poisoned — recovering inner state");
        poisoned.into_inner()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn recovers_value_after_poisoning_panic() {
        let m = Arc::new(Mutex::new(42_u32));
        let m2 = Arc::clone(&m);
        let handle = std::thread::spawn(move || {
            let mut g = m2.lock().unwrap();
            *g = 99;
            panic!("simulated panic while holding lock");
        });
        assert!(handle.join().is_err());
        assert_eq!(*lock_or_recover(&m), 99);
    }
}
