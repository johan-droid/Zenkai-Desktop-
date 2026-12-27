use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

struct TrackedTasks {
    shutting_down: bool,
    handles: Vec<JoinHandle<()>>,
}

/// Lightweight async task supervisor providing cooperative shutdown signaling,
/// active-task accounting, and per-request cancellation for IPC operations.
pub struct TaskSupervisor {
    shutdown_tx: watch::Sender<bool>,
    shutdown_rx: watch::Receiver<bool>,
    active_tasks: Arc<AtomicU64>,
    next_handle_id: AtomicU64,
    tasks: Mutex<TrackedTasks>,
    /// Keyed by host-monotonic `handle_id` -> `(wire_request_id, cancel_sender)` so a WebView
    /// reload resetting JS `nextId = 1` can never overwrite or delete an older in-flight request.
    inflight_requests: Mutex<HashMap<u64, (u64, watch::Sender<bool>)>>,
}

impl Default for TaskSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskSupervisor {
    pub fn new() -> Self {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        Self {
            shutdown_tx,
            shutdown_rx,
            active_tasks: Arc::new(AtomicU64::new(0)),
            next_handle_id: AtomicU64::new(1),
            tasks: Mutex::new(TrackedTasks {
                shutting_down: false,
                handles: Vec::new(),
            }),
            inflight_requests: Mutex::new(HashMap::new()),
        }
    }

    pub fn subscribe_shutdown(&self) -> watch::Receiver<bool> {
        self.shutdown_rx.clone()
    }

    pub fn is_shutting_down(&self) -> bool {
        *self.shutdown_rx.borrow()
    }

    pub fn active_count(&self) -> u64 {
        self.active_tasks.load(Ordering::Acquire)
    }

    pub fn inflight_count(&self) -> usize {
        self.inflight_requests.lock().map(|m| m.len()).unwrap_or(0)
    }

    /// Registers a collision-resistant cancellation handle for an in-flight IPC request.
    /// Returns `(handle_id, cancel_rx)` where `handle_id` is globally monotonic in this process.
    pub fn register_request_handle(&self, wire_id: u64) -> (u64, watch::Receiver<bool>) {
        let (tx, rx) = watch::channel(self.is_shutting_down());
        if wire_id == 0 {
            return (0, rx);
        }
        let handle_id = self.next_handle_id.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut map) = self.inflight_requests.lock() {
            map.insert(handle_id, (wire_id, tx));
        }
        (handle_id, rx)
    }

    /// Registers a cancellation token for an in-flight IPC request ID.
    pub fn register_request(&self, id: u64) -> watch::Receiver<bool> {
        self.register_request_handle(id).1
    }

    /// Signals cancellation for the most recent in-flight request matching `wire_id`.
    pub fn cancel_request(&self, wire_id: u64) -> bool {
        if wire_id == 0 {
            return false;
        }
        if let Ok(mut map) = self.inflight_requests.lock() {
            let target_handle = map
                .iter()
                .filter(|(_, (wid, _))| *wid == wire_id)
                .map(|(hid, _)| *hid)
                .max();
            if let Some(hid) = target_handle {
                if let Some((_, tx)) = map.remove(&hid) {
                    let _ = tx.send(true);
                    return true;
                }
            }
        }
        false
    }

    /// Removes the exact cancellation handle once that invocation completes.
    pub fn finish_request_handle(&self, handle_id: u64) {
        if handle_id == 0 {
            return;
        }
        if let Ok(mut map) = self.inflight_requests.lock() {
            map.remove(&handle_id);
        }
    }

    /// Removes the oldest matching wire request ID entry (legacy helper).
    pub fn finish_request(&self, wire_id: u64) {
        if wire_id == 0 {
            return;
        }
        if let Ok(mut map) = self.inflight_requests.lock() {
            let target_handle = map
                .iter()
                .filter(|(_, (wid, _))| *wid == wire_id)
                .map(|(hid, _)| *hid)
                .min();
            if let Some(hid) = target_handle {
                map.remove(&hid);
            }
        }
    }

    /// Spawns a background task tracked by this supervisor until completion, panic, or abort.
    ///
    /// Returns `true` if the task was accepted and tracked, or `false` if shutdown has already
    /// begun (in which case the future is dropped without incrementing `active_tasks` or spawning).
    pub fn spawn_tracked<F>(&self, fut: F) -> bool
    where
        F: Future<Output = ()> + Send + 'static,
    {
        struct ActiveTaskGuard(Arc<AtomicU64>);
        impl Drop for ActiveTaskGuard {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::AcqRel);
            }
        }
        let Ok(mut state) = self.tasks.lock() else {
            return false;
        };
        if state.shutting_down {
            return false;
        }
        let counter = Arc::clone(&self.active_tasks);
        counter.fetch_add(1, Ordering::AcqRel);
        let handle = tokio::spawn(async move {
            let _guard = ActiveTaskGuard(counter);
            fut.await;
        });
        state.handles.retain(|h| !h.is_finished());
        state.handles.push(handle);
        true
    }

    /// Signals shutdown, rejects any subsequent `spawn_tracked` calls, cancels all in-flight
    /// requests, waits up to `timeout` for tracked tasks to exit cleanly, then explicitly
    /// aborts and reaps any stragglers.
    pub async fn shutdown(&self, timeout: Duration) {
        let mut handles: Vec<JoinHandle<()>> = if let Ok(mut state) = self.tasks.lock() {
            state.shutting_down = true;
            let _ = self.shutdown_tx.send(true);
            std::mem::take(&mut state.handles)
        } else {
            let _ = self.shutdown_tx.send(true);
            Vec::new()
        };
        if let Ok(mut map) = self.inflight_requests.lock() {
            for (_, (_, tx)) in map.drain() {
                let _ = tx.send(true);
            }
        }

        let deadline = tokio::time::Instant::now() + timeout;
        let mut timed_out = false;
        for h in &mut handles {
            if timed_out || tokio::time::Instant::now() >= deadline {
                timed_out = true;
                h.abort();
                let _ = h.await;
                continue;
            }
            match tokio::time::timeout_at(deadline, &mut *h).await {
                Ok(_) => {}
                Err(_) => {
                    timed_out = true;
                    h.abort();
                    let _ = h.await;
                }
            }
        }
    }
}

/// Runs an async future bounded by both a timeout and a cooperative cancellation receiver.
pub async fn run_with_cancel_and_timeout<F, T>(
    fut: F,
    mut cancel_rx: watch::Receiver<bool>,
    timeout: Duration,
) -> Result<T, CancelOrTimeout>
where
    F: Future<Output = T>,
{
    if *cancel_rx.borrow() {
        return Err(CancelOrTimeout::Cancelled);
    }
    tokio::select! {
        res = tokio::time::timeout(timeout, fut) => {
            res.map_err(|_| CancelOrTimeout::Timeout)
        }
        _ = cancel_rx.changed() => {
            Err(CancelOrTimeout::Cancelled)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelOrTimeout {
    Cancelled,
    Timeout,
}
