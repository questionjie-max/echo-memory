use super::LibraryRepository;
use crate::error::{AppError, AppResult};
use crate::types::ProcessingJob;
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

/// 应用退出时被中断的任务统一写这个错误文案；启动恢复按它精确识别候选，
/// 不靠模糊匹配（改文案时两处会一起改）。
pub const INTERRUPTED_JOB_ERROR: &str = "上次处理因应用退出而中断，请重试";
/// 启动自动重排的尝试次数上限：超过后交还用户手动重试，避免坏文件反复空转。
pub const INTERRUPTED_RESUME_MAX_ATTEMPTS: i64 = 3;

impl LibraryRepository {
    pub fn create_job(&self, record_id: &str, job_type: &str) -> AppResult<ProcessingJob> {
        if job_type != "transcribe" && job_type != "analyze" {
            return Err(AppError::Invalid(format!("非法任务类型: {job_type}")));
        }
        // 确保记录存在（外键约束也会拦截，但提前给出明确错误）。
        self.get_record(record_id)?;
        let now = Utc::now().to_rfc3339();
        let job = ProcessingJob {
            id: Uuid::new_v4().to_string(),
            record_id: record_id.to_owned(),
            job_type: job_type.to_owned(),
            status: "queued".to_owned(),
            attempt_count: 0,
            last_error: None,
            stage: None,
            progress_current: 0,
            progress_total: 0,
            created_at: now.clone(),
            updated_at: now,
        };
        self.connect()?.execute(
            "INSERT INTO processing_jobs \
             (id, record_id, job_type, status, attempt_count, last_error, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                job.id,
                job.record_id,
                job.job_type,
                job.status,
                job.attempt_count,
                job.last_error,
                job.created_at
            ],
        )?;
        Ok(job)
    }

    pub fn list_jobs_for_record(&self, record_id: &str) -> AppResult<Vec<ProcessingJob>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "SELECT id, record_id, job_type, status, attempt_count, last_error, stage, progress_current, progress_total, created_at, updated_at \
             FROM processing_jobs WHERE record_id = ?1 ORDER BY created_at ASC",
        )?;
        let rows = statement
            .query_map(params![record_id], Self::map_job)?
            .collect::<Result<Vec<_>, rusqlite::Error>>()?;
        Ok(rows)
    }

    /// 更新任务状态；failed 时记录 last_error。
    /// attempt_count 只由 begin_job_run 在真正开始一次逻辑运行时递增，
    /// 不再随 preparing/transcribing/analyzing 状态迁移重复计数。
    pub fn update_job_status(
        &self,
        id: &str,
        status: &str,
        last_error: Option<&str>,
    ) -> AppResult<ProcessingJob> {
        Self::validate_processing_status(status)?;
        let now = Utc::now().to_rfc3339();
        let affected = self.connect()?.execute(
            "UPDATE processing_jobs \
             SET status = ?2, \
                 last_error = ?3, \
                 updated_at = ?4 \
             WHERE id = ?1",
            params![id, status, last_error, now],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("job {id}")));
        }
        self.get_job(id)
    }

    /// 真正开始一次逻辑运行时调用；状态迁移不再增加 attempt_count。
    pub fn begin_job_run(&self, id: &str) -> AppResult<ProcessingJob> {
        let now = Utc::now().to_rfc3339();
        let affected = self.connect()?.execute(
            "UPDATE processing_jobs SET attempt_count = attempt_count + 1, updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("job {id}")));
        }
        self.get_job(id)
    }

    /// 原子预留 queued/failed 转写任务，避免两个实例同时通过“先查再改”。
    pub fn claim_queued_transcription(&self, record_id: &str) -> AppResult<Option<ProcessingJob>> {
        let now = Utc::now().to_rfc3339();
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let affected = transaction.execute(
            "UPDATE processing_jobs SET status = 'preparing', last_error = NULL, updated_at = ?2 \
             WHERE id = ( \
               SELECT id FROM processing_jobs \
               WHERE record_id = ?1 AND job_type = 'transcribe' AND status IN ('queued', 'failed') \
               ORDER BY created_at ASC LIMIT 1 \
             ) AND status IN ('queued', 'failed')",
            params![record_id, now],
        )?;
        if affected == 0 {
            return Ok(None);
        }
        transaction.execute(
            "UPDATE records SET processing_status = 'preparing', updated_at = ?2 WHERE id = ?1",
            params![record_id, now],
        )?;
        transaction.commit()?;
        self.list_jobs_for_record(record_id)?
            .into_iter()
            .find(|job| job.job_type == "transcribe" && job.status == "preparing")
            .map(Some)
            .ok_or_else(|| AppError::NotFound(format!("record {record_id} transcription job")))
    }

    pub fn claim_paused_transcription(&self, record_id: &str) -> AppResult<Option<ProcessingJob>> {
        let now = Utc::now().to_rfc3339();
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let affected = transaction.execute(
            "UPDATE processing_jobs SET status = 'preparing', last_error = NULL, updated_at = ?2 \
             WHERE id = ( \
               SELECT id FROM processing_jobs \
               WHERE record_id = ?1 AND job_type = 'transcribe' AND status = 'paused' \
               ORDER BY updated_at DESC LIMIT 1 \
             ) AND status = 'paused'",
            params![record_id, now],
        )?;
        if affected == 0 {
            return Ok(None);
        }
        transaction.execute(
            "UPDATE records SET processing_status = 'preparing', updated_at = ?2 WHERE id = ?1",
            params![record_id, now],
        )?;
        transaction.commit()?;
        self.list_jobs_for_record(record_id)?
            .into_iter()
            .find(|job| job.job_type == "transcribe" && job.status == "preparing")
            .map(Some)
            .ok_or_else(|| AppError::NotFound(format!("record {record_id} transcription job")))
    }

    pub fn claim_interrupted_transcription(&self, job_id: &str) -> AppResult<bool> {
        let now = Utc::now().to_rfc3339();
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let affected = transaction.execute(
            "UPDATE processing_jobs SET status = 'preparing', last_error = NULL, updated_at = ?2 \
             WHERE id = ?1 AND job_type = 'transcribe' AND status = 'failed' AND last_error = ?3",
            params![job_id, now, INTERRUPTED_JOB_ERROR],
        )?;
        if affected > 0 {
            let record_id: String = transaction.query_row(
                "SELECT record_id FROM processing_jobs WHERE id = ?1",
                params![job_id],
                |row| row.get(0),
            )?;
            transaction.execute(
                "UPDATE records SET processing_status = 'preparing', updated_at = ?2 WHERE id = ?1",
                params![record_id, now],
            )?;
        }
        transaction.commit()?;
        Ok(affected > 0)
    }

    pub fn update_job_progress(
        &self,
        id: &str,
        stage: &str,
        current: i64,
        total: i64,
    ) -> AppResult<ProcessingJob> {
        if stage.trim().is_empty() || current < 0 || total < 0 || (total > 0 && current > total) {
            return Err(AppError::Invalid("处理进度无效".to_owned()));
        }
        let affected = self.connect()?.execute(
            "UPDATE processing_jobs SET stage = ?2, progress_current = ?3, progress_total = ?4, updated_at = ?5 WHERE id = ?1",
            params![id, stage.trim(), current, total, Utc::now().to_rfc3339()],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("job {id}")));
        }
        self.get_job(id)
    }

    pub fn get_job(&self, id: &str) -> AppResult<ProcessingJob> {
        self.connect()?
            .query_row(
                "SELECT id, record_id, job_type, status, attempt_count, last_error, stage, progress_current, progress_total, created_at, updated_at \
                 FROM processing_jobs WHERE id = ?1",
                params![id],
                Self::map_job,
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound(format!("job {id}")))
    }

    /// 取下一个 queued 任务（FIFO），供后台调度器拉取。
    pub fn next_queued_job(&self) -> AppResult<Option<ProcessingJob>> {
        self.connect()?
            .query_row(
                "SELECT id, record_id, job_type, status, attempt_count, last_error, stage, progress_current, progress_total, created_at, updated_at \
                 FROM processing_jobs WHERE status = 'queued' ORDER BY created_at ASC LIMIT 1",
                [],
                Self::map_job,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn recover_interrupted_processing_jobs(&self) -> AppResult<usize> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let stale_cutoff = (Utc::now() - chrono::Duration::seconds(20)).to_rfc3339();
        let error = INTERRUPTED_JOB_ERROR;
        // 有最近心跳的 run 说明另一个实例仍在工作，不能误伤；旧任务没有 run，
        // 或租约心跳已停，才标记为中断等待恢复。
        let changed = transaction.execute(
            "UPDATE processing_jobs SET status = 'failed', last_error = ?1, updated_at = ?2 \
             WHERE status IN ('preparing', 'transcribing', 'analyzing') \
               AND NOT EXISTS ( \
                 SELECT 1 FROM transcription_runs WHERE transcription_runs.job_id = processing_jobs.id \
                   AND transcription_runs.heartbeat_at > ?3 \
               )",
            params![error, now, stale_cutoff],
        )?;
        transaction.execute(
            "UPDATE records SET processing_status = CASE WHEN EXISTS(SELECT 1 FROM transcript_versions WHERE transcript_versions.record_id = records.id AND transcript_versions.status = 'completed') THEN 'completed' ELSE 'failed' END, updated_at = ?1 \
             WHERE processing_status IN ('preparing', 'transcribing', 'analyzing') \
               AND NOT EXISTS ( \
                 SELECT 1 FROM processing_jobs JOIN transcription_runs ON transcription_runs.job_id = processing_jobs.id \
                 WHERE processing_jobs.record_id = records.id \
                   AND processing_jobs.status IN ('preparing', 'transcribing', 'analyzing') \
                   AND transcription_runs.heartbeat_at > ?2 \
               )",
            params![now, stale_cutoff],
        )?;
        transaction.commit()?;
        Ok(changed)
    }

    /// 启动自动重排的候选：被应用退出中断的转写任务。
    /// 不再用失真的 attempt_count 卡死长录音；真正的重试预算由块级 attempt_count 控制。
    pub fn interrupted_transcriptions(&self) -> AppResult<Vec<(String, String)>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "SELECT jobs.record_id, jobs.id FROM processing_jobs AS jobs \
             JOIN records ON records.id = jobs.record_id \
             WHERE jobs.job_type = 'transcribe' AND jobs.status = 'failed' \
               AND jobs.last_error = ?1 \
             ORDER BY jobs.updated_at ASC",
        )?;
        let rows = statement
            .query_map(params![INTERRUPTED_JOB_ERROR], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<Result<Vec<_>, rusqlite::Error>>()?;
        Ok(rows)
    }

    fn map_job(row: &Row<'_>) -> rusqlite::Result<ProcessingJob> {
        Ok(ProcessingJob {
            id: row.get(0)?,
            record_id: row.get(1)?,
            job_type: row.get(2)?,
            status: row.get(3)?,
            attempt_count: row.get(4)?,
            last_error: row.get(5)?,
            stage: row.get(6)?,
            progress_current: row.get(7)?,
            progress_total: row.get(8)?,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
        })
    }
}
