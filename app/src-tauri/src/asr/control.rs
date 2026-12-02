use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// 跨 Rust worker 与 whisper.cpp callback 共享的取消/超时/心跳状态。
/// callback 内只能读写 atomic，不能写数据库或发事件。
#[derive(Debug)]
pub struct TranscriptionControl {
    cancelled: AtomicBool,
    last_progress_ms: AtomicU64,
    deadline: Mutex<Option<Instant>>,
}

impl TranscriptionControl {
    pub fn new() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            last_progress_ms: AtomicU64::new(0),
            deadline: Mutex::new(None),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn set_deadline(&self, duration: Duration) {
        *self.deadline.lock().unwrap_or_else(|error| error.into_inner()) =
            Some(Instant::now() + duration);
    }

    pub fn should_abort(&self) -> bool {
        if self.is_cancelled() {
            return true;
        }
        self.deadline
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_some_and(|deadline| Instant::now() >= deadline)
    }

    pub fn mark_progress(&self) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        self.last_progress_ms.store(now, Ordering::SeqCst);
    }

    pub fn last_progress_ms(&self) -> u64 {
        self.last_progress_ms.load(Ordering::SeqCst)
    }
}

impl Default for TranscriptionControl {
    fn default() -> Self {
        Self::new()
    }
}

fn controls() -> &'static Mutex<HashMap<String, Arc<TranscriptionControl>>> {
    static CONTROLS: OnceLock<Mutex<HashMap<String, Arc<TranscriptionControl>>>> = OnceLock::new();
    CONTROLS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn register_control(job_id: &str, control: Arc<TranscriptionControl>) {
    controls()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(job_id.to_owned(), control);
}

pub fn unregister_control(job_id: &str) {
    controls()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(job_id);
}

pub fn request_stop(job_id: &str) {
    if let Some(control) = controls()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(job_id)
    {
        control.cancel();
    }
}

pub fn control(job_id: &str) -> Option<Arc<TranscriptionControl>> {
    controls()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(job_id)
        .cloned()
}
