//! Tauri 托管应用状态。资料库只包含本地文件与 SQLite。

use crate::error::AppResult;
use crate::library::ManagedLibrary;
use crate::types::{MemoryGenerationJob, MemoryGenerationStatus, MemorySnapshot};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// 全局重任务（Whisper 转写、Ollama 分析、知识索引）并发上限。
/// 批量导入时防止同时启动多个本机模型任务拖垮整机。
/// 可用环境变量 `ECHO_MAX_HEAVY_JOBS`（1–8）覆盖。
const DEFAULT_MAX_HEAVY_JOBS: usize = 2;

/// 进程级重任务并发闸门：`acquire()` 阻塞直到拿到名额，守卫 drop 时释放。
/// 转写与分析运行在各自的后台线程里，同一线程内不会嵌套 acquire，因此不会自锁。
#[derive(Clone)]
pub struct JobLimiter {
    inner: Arc<JobLimiterInner>,
}

struct JobLimiterInner {
    max: usize,
    active: Mutex<usize>,
    idle: Condvar,
}

impl JobLimiter {
    pub fn new(max: usize) -> Self {
        Self {
            inner: Arc::new(JobLimiterInner {
                max,
                active: Mutex::new(0),
                idle: Condvar::new(),
            }),
        }
    }

    pub fn acquire(&self) -> JobPermit {
        let mut active = self.inner.active.lock().expect("重任务并发计数锁不可用");
        while *active >= self.inner.max {
            active = self
                .inner
                .idle
                .wait(active)
                .expect("重任务并发计数锁不可用");
        }
        *active += 1;
        JobPermit {
            inner: Arc::clone(&self.inner),
        }
    }

    pub fn max(&self) -> usize {
        self.inner.max
    }
}

/// `acquire` 返回的 RAII 名额：离开作用域自动释放并唤醒下一个等待线程。
pub struct JobPermit {
    inner: Arc<JobLimiterInner>,
}

impl Drop for JobPermit {
    fn drop(&mut self) {
        if let Ok(mut active) = self.inner.active.lock() {
            *active = active.saturating_sub(1);
            self.inner.idle.notify_one();
        }
    }
}

static HEAVY_JOB_LIMITER: OnceLock<JobLimiter> = OnceLock::new();

/// 进程全局重任务闸门。后台线程（含无法访问 `AppState` 的内部路径）统一从这里取名额。
pub fn heavy_job_limiter() -> &'static JobLimiter {
    HEAVY_JOB_LIMITER.get_or_init(|| {
        let max = std::env::var("ECHO_MAX_HEAVY_JOBS")
            .ok()
            .and_then(|value| value.trim().parse::<usize>().ok())
            .map_or(DEFAULT_MAX_HEAVY_JOBS, |value| value.clamp(1, 8));
        JobLimiter::new(max)
    })
}

/// 本机 ASR 解码串行：全量转写与实时预览共用，避免 Metal/CPU 争抢和内存峰值。
pub fn asr_job_limiter() -> &'static JobLimiter {
    static ASR_JOB_LIMITER: OnceLock<JobLimiter> = OnceLock::new();
    ASR_JOB_LIMITER.get_or_init(|| JobLimiter::new(1))
}

/// 导出票据：前端「打开保存对话框」与「真正写文件」之间的一次性凭证。
///
/// 存在的原因：导出命令的目标路径是前端直传的字符串。没有这道闸，
/// 任何能触达 invoke 的代码（XSS/被投毒的依赖）都可以让后端把任意内容
/// 写到任意路径——最致命的目标是库目录下的 memory.db。
/// 票据只在用户真实走过对话框时签发（5 分钟有效、一次一码），
/// 没票的导出一律拒绝。
static EXPORT_TICKETS: OnceLock<Mutex<HashMap<String, std::time::Instant>>> = OnceLock::new();

const EXPORT_TICKET_TTL: std::time::Duration = std::time::Duration::from_secs(300);

fn export_tickets() -> &'static Mutex<HashMap<String, std::time::Instant>> {
    EXPORT_TICKETS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 签发一张导出票据（前端在弹出保存对话框前调用）。
pub fn issue_export_ticket() -> String {
    let ticket = uuid::Uuid::new_v4().to_string();
    let mut tickets = export_tickets()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let now = std::time::Instant::now();
    tickets.retain(|_, issued| now.duration_since(*issued) < EXPORT_TICKET_TTL);
    tickets.insert(ticket.clone(), now);
    ticket
}

/// 核销一张导出票据。过期、不存在、已使用都返回 false。
pub fn consume_export_ticket(ticket: &str) -> bool {
    let mut tickets = export_tickets()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let now = std::time::Instant::now();
    tickets.retain(|_, issued| now.duration_since(*issued) < EXPORT_TICKET_TTL);
    tickets
        .remove(ticket)
        .is_some_and(|issued| now.duration_since(issued) < EXPORT_TICKET_TTL)
}

// ---------------------------------------------------------------------------
// 第三方连接验证票据：草稿诊断（不落盘测试）通过后签发，save_and_verify 提交
// 时核销。与导出票据同一威胁模型：能触达 invoke 的代码不能凭空给一份未测试
// 的配置盖上「已验证」章。票据绑定 target/provider/base_url/model/凭据摘要，
// 任一不符即拒绝复用；纯进程内存，不落盘、不跨重启。
// ---------------------------------------------------------------------------

const VERIFY_TICKET_TTL: std::time::Duration = std::time::Duration::from_secs(600);

struct VerifyTicket {
    target: String,
    provider_id: String,
    /// 规范化后的地址（去尾斜杠）。
    base_url: String,
    model: String,
    credentials_digest: String,
    issued_at: std::time::Instant,
}

static VERIFY_TICKETS: OnceLock<Mutex<HashMap<String, VerifyTicket>>> = OnceLock::new();

fn verify_tickets() -> &'static Mutex<HashMap<String, VerifyTicket>> {
    VERIFY_TICKETS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 票据凭据摘要的 HMAC 密钥：进程首次需要时由 OS 随机熵生成，
/// 只存在于此处——不落盘、不进日志、不返回前端。
fn diagnosis_hmac_key() -> &'static [u8; 32] {
    static KEY: OnceLock<[u8; 32]> = OnceLock::new();
    KEY.get_or_init(|| {
        let mut key = [0_u8; 32];
        let first = uuid::Uuid::new_v4().as_u128().to_le_bytes();
        let second = uuid::Uuid::new_v4().as_u128().to_le_bytes();
        key[..16].copy_from_slice(&first);
        key[16..].copy_from_slice(&second);
        key
    })
}

/// 凭据集合摘要：按解析后（trim 非空）的键值对计算 HMAC-SHA256，
/// 与表单原文无关——回退已保存凭据时两次解析结果一致即可通过。
pub fn credentials_digest(credentials: &std::collections::BTreeMap<String, String>) -> String {
    use hmac::Mac as _;

    let normalized: std::collections::BTreeMap<&str, &str> = credentials
        .iter()
        .map(|(key, value)| (key.as_str(), value.trim()))
        .filter(|(_, value)| !value.is_empty())
        .collect();
    let payload = serde_json::to_string(&normalized).unwrap_or_default();
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(diagnosis_hmac_key())
        .expect("HMAC 密钥长度合法");
    mac.update(payload.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 诊断通过时签发一张验证票据。
pub fn issue_verification_ticket(
    target: &str,
    provider_id: &str,
    base_url: &str,
    model: &str,
    credentials: &std::collections::BTreeMap<String, String>,
) -> String {
    let ticket = uuid::Uuid::new_v4().to_string();
    let mut tickets = verify_tickets()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let now = std::time::Instant::now();
    tickets.retain(|_, ticket| now.duration_since(ticket.issued_at) < VERIFY_TICKET_TTL);
    tickets.insert(
        ticket.clone(),
        VerifyTicket {
            target: target.to_owned(),
            provider_id: provider_id.to_owned(),
            base_url: base_url.trim().trim_end_matches('/').to_owned(),
            model: model.trim().to_owned(),
            credentials_digest: credentials_digest(credentials),
            issued_at: now,
        },
    );
    ticket
}

/// 核销一张验证票据：target/provider/base_url/model/凭据摘要全部一致才通过，
/// 通过即消费（一次性）。字段不符不消费（用户重填正确凭据后仍可复用剩余时效），
/// 过期与不存在一律拒绝。
pub fn consume_verification_ticket(
    ticket: &str,
    target: &str,
    provider_id: &str,
    base_url: &str,
    model: &str,
    credentials: &std::collections::BTreeMap<String, String>,
) -> bool {
    let mut tickets = verify_tickets()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let now = std::time::Instant::now();
    let Some(stored) = tickets.get(ticket) else {
        return false;
    };
    if now.duration_since(stored.issued_at) >= VERIFY_TICKET_TTL {
        tickets.remove(ticket);
        return false;
    }
    let base_matches = stored.base_url == base_url.trim().trim_end_matches('/');
    let matches = stored.target == target
        && stored.provider_id == provider_id
        && base_matches
        && stored.model == model.trim()
        && stored.credentials_digest == credentials_digest(credentials);
    if matches {
        tickets.remove(ticket);
    }
    matches
}

#[cfg(test)]
pub(crate) fn expire_all_verification_tickets() {
    let mut tickets = verify_tickets()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let expired = std::time::Instant::now() - VERIFY_TICKET_TTL;
    for ticket in tickets.values_mut() {
        ticket.issued_at = expired;
    }
}

#[derive(Clone)]
pub struct AppState {
    pub library: ManagedLibrary,
    pub recording: crate::recording::RecordingController,
    pub system_audio: crate::system_audio::SystemAudioController,
    pub dual: crate::dual_recording::DualRecordingController,
    pub live_transcripts: crate::live_transcript::LiveTranscriptManager,
    cancelled_generations: Arc<Mutex<HashSet<String>>>,
    generation_jobs: Arc<Mutex<HashMap<String, MemoryGenerationJob>>>,
    active_knowledge_indexes: Arc<Mutex<HashSet<String>>>,
    memory_update_revision: Arc<AtomicU64>,
}

impl AppState {
    /// 依据资料库根目录初始化迁移和受管理目录。
    pub fn initialize(library_root: PathBuf) -> AppResult<Self> {
        let library = ManagedLibrary::open(library_root)?;
        let repository = library.repository();
        repository.recover_interrupted_memory_snapshots()?;
        repository.recover_interrupted_knowledge_indexes()?;
        repository.recover_interrupted_processing_jobs()?;
        repository.recover_interrupted_recording_sessions()?;
        // 崩溃遗留的 generating 纪要复位为 failed（可重试），避免永久卡死。
        let _ = repository.recover_stale_minutes_generating();
        // 启动时静默清理一次可再生的中间文件（崩溃残留的预处理 WAV 等）。
        // 失败不阻塞启动：清理本来只是防堆积，用户还可以在设置里手动清理。
        let _ = crate::storage::run_cleanup(&library);
        Ok(Self {
            library,
            recording: crate::recording::RecordingController::default(),
            system_audio: crate::system_audio::SystemAudioController::default(),
            dual: crate::dual_recording::DualRecordingController::default(),
            live_transcripts: crate::live_transcript::LiveTranscriptManager::default(),
            cancelled_generations: Arc::new(Mutex::new(HashSet::new())),
            generation_jobs: Arc::new(Mutex::new(HashMap::new())),
            active_knowledge_indexes: Arc::new(Mutex::new(HashSet::new())),
            memory_update_revision: Arc::new(AtomicU64::new(0)),
        })
    }

    pub fn register_transcription_control(
        &self,
        job_id: &str,
        control: std::sync::Arc<crate::asr::control::TranscriptionControl>,
    ) {
        crate::asr::control::register_control(job_id, control);
    }

    pub fn unregister_transcription_control(&self, job_id: &str) {
        crate::asr::control::unregister_control(job_id);
    }

    pub fn request_transcription_stop(&self, job_id: &str) {
        crate::asr::control::request_stop(job_id);
    }

    pub fn cancel_generation(&self, generation_id: &str) -> Option<MemoryGenerationJob> {
        if let Ok(mut cancelled) = self.cancelled_generations.lock() {
            cancelled.insert(generation_id.to_owned());
        }
        self.update_generation_job(generation_id, None, MemoryGenerationStatus::Cancelled, None)
    }

    pub fn clear_generation_cancel(&self, generation_id: &str) {
        if let Ok(mut cancelled) = self.cancelled_generations.lock() {
            cancelled.remove(generation_id);
        }
    }

    pub fn is_generation_cancelled(&self, generation_id: &str) -> bool {
        self.cancelled_generations
            .lock()
            .map(|cancelled| cancelled.contains(generation_id))
            .unwrap_or(false)
    }

    pub fn start_generation_job(&self, generation_id: &str) -> AppResult<MemoryGenerationJob> {
        if generation_id.trim().is_empty() {
            return Err(crate::error::AppError::Invalid(
                "生成任务 ID 不能为空".to_owned(),
            ));
        }
        self.clear_generation_cancel(generation_id);
        let mut jobs = self
            .generation_jobs
            .lock()
            .map_err(|_| crate::error::AppError::Invalid("生成任务状态不可用".to_owned()))?;
        if jobs
            .get(generation_id)
            .is_some_and(|job| job.status == MemoryGenerationStatus::Generating)
        {
            return Err(crate::error::AppError::Invalid(
                "该生成任务正在运行".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        let job = MemoryGenerationJob {
            generation_id: generation_id.to_owned(),
            snapshot_id: None,
            status: MemoryGenerationStatus::Generating,
            error_message: None,
            started_at: now.clone(),
            updated_at: now,
        };
        jobs.insert(generation_id.to_owned(), job.clone());
        Ok(job)
    }

    pub fn generation_job(&self, generation_id: &str) -> Option<MemoryGenerationJob> {
        self.generation_jobs
            .lock()
            .ok()
            .and_then(|jobs| jobs.get(generation_id).cloned())
    }

    pub fn finish_generation_job(&self, generation_id: &str, snapshot: &MemorySnapshot) {
        self.update_generation_job(
            generation_id,
            Some(snapshot.id.clone()),
            snapshot.status.clone(),
            snapshot.error_message.clone(),
        );
    }

    pub fn fail_generation_job(&self, generation_id: &str, error_message: String) {
        self.update_generation_job(
            generation_id,
            None,
            MemoryGenerationStatus::Failed,
            Some(error_message),
        );
    }

    fn update_generation_job(
        &self,
        generation_id: &str,
        snapshot_id: Option<String>,
        status: MemoryGenerationStatus,
        error_message: Option<String>,
    ) -> Option<MemoryGenerationJob> {
        let mut jobs = self.generation_jobs.lock().ok()?;
        let job = jobs.get_mut(generation_id)?;
        if job.status == MemoryGenerationStatus::Cancelled
            && status != MemoryGenerationStatus::Cancelled
        {
            return Some(job.clone());
        }
        if snapshot_id.is_some() {
            job.snapshot_id = snapshot_id;
        }
        job.status = status;
        job.error_message = error_message;
        job.updated_at = Utc::now().to_rfc3339();
        Some(job.clone())
    }

    pub fn start_knowledge_index(&self, scope_key: &str) -> AppResult<()> {
        let mut active = self
            .active_knowledge_indexes
            .lock()
            .map_err(|_| crate::error::AppError::Invalid("知识索引任务状态不可用".to_owned()))?;
        if !active.insert(scope_key.to_owned()) {
            return Err(crate::error::AppError::Invalid(
                "该范围的知识索引正在建立，请稍候".to_owned(),
            ));
        }
        Ok(())
    }

    pub fn finish_knowledge_index(&self, scope_key: &str) {
        if let Ok(mut active) = self.active_knowledge_indexes.lock() {
            active.remove(scope_key);
        }
    }

    pub fn schedule_memory_update(&self) -> u64 {
        self.memory_update_revision.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn is_latest_memory_update(&self, revision: u64) -> bool {
        self.memory_update_revision.load(Ordering::SeqCst) == revision
    }
}

/// 默认资料库根目录：优先 `ECHO_LIBRARY_ROOT`，否则用户主目录下
/// `Library/Application Support/回声记忆`（对齐「架构与数据.md」macOS 约定）。
pub fn default_library_root() -> PathBuf {
    if let Ok(custom) = std::env::var("ECHO_LIBRARY_ROOT") {
        return PathBuf::from(custom);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("回声记忆")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{MemoryScope, MemorySnapshotResult, MemoryViewKind};
    use std::fs;
    use uuid::Uuid;

    fn test_state() -> (AppState, PathBuf) {
        let root = std::env::temp_dir().join(format!("echo-memory-state-{}", Uuid::new_v4()));
        (AppState::initialize(root.clone()).unwrap(), root)
    }

    fn snapshot(status: MemoryGenerationStatus) -> MemorySnapshot {
        let now = Utc::now().to_rfc3339();
        MemorySnapshot {
            id: "snapshot-1".to_owned(),
            view_kind: MemoryViewKind::Map,
            scope: MemoryScope {
                kind: "all".to_owned(),
                project_id: None,
            },
            range_start: None,
            range_end: None,
            status,
            provider: "openai-compatible".to_owned(),
            model: "test-model".to_owned(),
            source_record_ids: vec!["record-1".to_owned()],
            request_hash: "hash".to_owned(),
            result: MemorySnapshotResult::default(),
            quality_warning: None,
            error_message: None,
            is_stale: false,
            version: 1,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    #[test]
    fn initialize_recovers_snapshots_left_generating_by_a_previous_process() {
        let (state, root) = test_state();
        let scope = MemoryScope {
            kind: "all".to_owned(),
            project_id: None,
        };
        let snapshot = state
            .library
            .repository()
            .create_memory_snapshot(
                &MemoryViewKind::Map,
                &scope,
                (None, None),
                "test-model",
                &[],
                "interrupted-hash",
            )
            .unwrap();
        drop(state);

        let recovered_state = AppState::initialize(root.clone()).unwrap();
        let recovered = recovered_state
            .library
            .repository()
            .get_memory_snapshot(&snapshot.id)
            .unwrap();
        assert_eq!(recovered.status, MemoryGenerationStatus::Failed);
        assert!(recovered
            .error_message
            .as_deref()
            .is_some_and(|message| message.contains("应用退出而中断")));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn generation_jobs_reach_terminal_states() {
        let (state, root) = test_state();

        let started = state.start_generation_job("success").unwrap();
        assert_eq!(started.status, MemoryGenerationStatus::Generating);
        state.finish_generation_job("success", &snapshot(MemoryGenerationStatus::Completed));
        let completed = state.generation_job("success").unwrap();
        assert_eq!(completed.status, MemoryGenerationStatus::Completed);
        assert_eq!(completed.snapshot_id.as_deref(), Some("snapshot-1"));

        state.start_generation_job("failure").unwrap();
        state.fail_generation_job("failure", "provider error".to_owned());
        let failed = state.generation_job("failure").unwrap();
        assert_eq!(failed.status, MemoryGenerationStatus::Failed);
        assert_eq!(failed.error_message.as_deref(), Some("provider error"));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cancelled_job_cannot_be_overwritten_by_background_completion() {
        let (state, root) = test_state();
        state.start_generation_job("cancelled").unwrap();
        let cancelled = state.cancel_generation("cancelled").unwrap();
        assert_eq!(cancelled.status, MemoryGenerationStatus::Cancelled);

        state.finish_generation_job("cancelled", &snapshot(MemoryGenerationStatus::Completed));
        let final_job = state.generation_job("cancelled").unwrap();
        assert_eq!(final_job.status, MemoryGenerationStatus::Cancelled);
        assert!(final_job.snapshot_id.is_none());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn duplicate_running_job_is_rejected_and_revisions_are_monotonic() {
        let (state, root) = test_state();
        state.start_generation_job("same").unwrap();
        assert!(state.start_generation_job("same").is_err());

        let first = state.schedule_memory_update();
        let second = state.schedule_memory_update();
        assert!(second > first);
        assert!(!state.is_latest_memory_update(first));
        assert!(state.is_latest_memory_update(second));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn job_limiter_releases_permits_and_unblocks_waiters() {
        let limiter = JobLimiter::new(1);
        assert_eq!(limiter.max(), 1);
        let first = limiter.acquire();

        let waiter = std::thread::spawn({
            let limiter = limiter.clone();
            move || {
                let _permit = limiter.acquire();
                "acquired"
            }
        });
        assert!(!waiter.is_finished());
        drop(first);
        assert_eq!(waiter.join().unwrap(), "acquired");
    }

    #[test]
    fn job_limiter_allows_up_to_max_concurrent_permits() {
        let limiter = JobLimiter::new(2);
        let _first = limiter.acquire();
        let second = limiter.acquire();
        let overflow = std::thread::spawn({
            let limiter = limiter.clone();
            move || limiter.acquire()
        });
        assert!(!overflow.is_finished());
        drop(second);
        let _released = overflow.join().unwrap();
    }

    #[test]
    fn global_heavy_job_limiter_has_bounded_capacity() {
        let limiter = heavy_job_limiter();
        assert!((1..=8).contains(&limiter.max()));
    }

    // ---- 验证票据生命周期 ----

    use std::collections::BTreeMap;

    fn sample_credentials() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("apiKey".to_owned(), "test-key-abc".to_owned()),
        ])
    }

    fn issue_sample_ticket() -> String {
        super::issue_verification_ticket(
            "analysis",
            "dashscope",
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "qwen-turbo",
            &sample_credentials(),
        )
    }

    fn consume_sample(ticket: &str) -> bool {
        super::consume_verification_ticket(
            ticket,
            "analysis",
            "dashscope",
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "qwen-turbo",
            &sample_credentials(),
        )
    }

    #[test]
    fn verification_ticket_is_one_time_and_matches_exact_fields() {
        let ticket = issue_sample_ticket();
        assert!(consume_sample(&ticket));
        // 一次性：再次核销必须失败。
        assert!(!consume_sample(&ticket));
    }

    #[test]
    fn verification_ticket_rejects_wrong_target() {
        let ticket = issue_sample_ticket();
        assert!(!super::consume_verification_ticket(
            &ticket,
            "transcription", // target 不符：分析诊断的票据不能验证转写
            "dashscope",
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "qwen-turbo",
            &sample_credentials(),
        ));
        // 不匹配不消费：字段修正后仍可核销。
        assert!(consume_sample(&ticket));
    }

    #[test]
    fn verification_ticket_rejects_changed_model_or_provider() {
        let ticket = issue_sample_ticket();
        assert!(!super::consume_verification_ticket(
            &ticket,
            "analysis",
            "dashscope",
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "qwen-plus", // 模型换了
            &sample_credentials(),
        ));
        assert!(!super::consume_verification_ticket(
            &ticket,
            "analysis",
            "zhipu", // 服务商换了
            "https://open.bigmodel.cn/api/paas/v4",
            "qwen-turbo",
            &sample_credentials(),
        ));
        assert!(consume_sample(&ticket));
    }

    #[test]
    fn verification_ticket_rejects_changed_credentials() {
        let ticket = issue_sample_ticket();
        let rotated = BTreeMap::from([("apiKey".to_owned(), "test-key-rotated".to_owned())]);
        assert!(!super::consume_verification_ticket(
            &ticket,
            "analysis",
            "dashscope",
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "qwen-turbo",
            &rotated,
        ));
        assert!(consume_sample(&ticket));
    }

    #[test]
    fn verification_ticket_normalizes_base_url_trailing_slash() {
        let ticket = issue_sample_ticket();
        assert!(super::consume_verification_ticket(
            &ticket,
            "analysis",
            "dashscope",
            "https://dashscope.aliyuncs.com/compatible-mode/v1/", // 尾斜杠
            "qwen-turbo",
            &sample_credentials(),
        ));
    }

    #[test]
    fn expired_verification_ticket_is_rejected() {
        let ticket = issue_sample_ticket();
        super::expire_all_verification_tickets();
        assert!(!consume_sample(&ticket), "过期票据必须拒绝");
        // 拒绝即清除。
        assert!(!consume_sample(&ticket));
    }

    #[test]
    fn credentials_digest_ignores_blank_values_and_whitespace() {
        let a = BTreeMap::from([
            ("apiKey".to_owned(), "  key  ".to_owned()),
            ("appId".to_owned(), "125".to_owned()),
            ("blank".to_owned(), "   ".to_owned()),
        ]);
        let b = BTreeMap::from([
            ("apiKey".to_owned(), "key".to_owned()),
            ("appId".to_owned(), "125".to_owned()),
        ]);
        assert_eq!(super::credentials_digest(&a), super::credentials_digest(&b));
        let rotated = BTreeMap::from([("apiKey".to_owned(), "other".to_owned())]);
        assert_ne!(super::credentials_digest(&a), super::credentials_digest(&rotated));
    }
}
