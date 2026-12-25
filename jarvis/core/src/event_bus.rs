//! Lightweight process-wide wake signal for reactive SSE push without busy polling.

use std::sync::{
    OnceLock,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;
use tokio::sync::Notify;

static NOTIFY: OnceLock<Notify> = OnceLock::new();
static SEQ: AtomicU64 = AtomicU64::new(0);

fn notify() -> &'static Notify {
    NOTIFY.get_or_init(Notify::new)
}

/// Signals all waiting SSE streams that observable speaker state changed.
pub fn wake() {
    SEQ.fetch_add(1, Ordering::Release);
    notify().notify_waiters();
}

/// Waits until `wake()` is called or `timeout` elapses.
/// Captures the notification future before checking `SEQ` so wakeups cannot be lost.
pub async fn wait_or_timeout(timeout: Duration) {
    let seen = SEQ.load(Ordering::Acquire);
    let fut = notify().notified();
    if SEQ.load(Ordering::Acquire) != seen {
        return;
    }
    let _ = tokio::time::timeout(timeout, fut).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn wake_unblocks_wait_immediately() {
        let waiter = tokio::spawn(async {
            let t0 = std::time::Instant::now();
            wait_or_timeout(Duration::from_secs(5)).await;
            t0.elapsed()
        });
        tokio::time::sleep(Duration::from_millis(15)).await;
        wake();
        let elapsed = waiter.await.unwrap();
        assert!(elapsed < Duration::from_millis(500), "expected fast wakeup, got {elapsed:?}");
    }
}
