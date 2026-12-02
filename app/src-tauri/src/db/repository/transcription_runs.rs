use super::LibraryRepository;
use crate::error::{AppError, AppResult};
use crate::types::{TranscriptSegment, TranscriptSegmentInput, TranscriptVersion};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;

const PUBLISH_MIN_COVERAGE_BPS: i64 = 8_000;

#[derive(Debug, Clone)]
pub(crate) struct NewTranscriptionRun {
    pub job_id: String,
    pub record_id: String,
    pub owner_token: String,
    pub input_fingerprint: String,
    pub plan_hash: String,
    pub engine: String,
    pub model: String,
    pub language: String,
    pub pipeline_version: String,
    pub preprocessing_json: String,
    pub chunk_total: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TranscriptionRunRow {
    pub job_id: String,
    pub record_id: String,
    pub owner_token: Option<String>,
    pub lease_expires_at: Option<String>,
    pub heartbeat_at: Option<String>,
    pub cancel_requested_at: Option<String>,
    pub input_fingerprint: String,
    pub plan_hash: String,
    pub engine: String,
    pub model: String,
    pub language: String,
    pub pipeline_version: String,
    pub preprocessing_json: String,
    pub chunk_total: i64,
    pub run_count: i64,
    pub outcome: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ChunkCheckpoint {
    pub chunk_index: usize,
    pub sample_start: usize,
    pub sample_end: usize,
    pub accept_start_ms: i64,
    pub accept_end_ms: i64,
    pub status: String,
    pub attempt_count: i64,
    pub result_json: Option<String>,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub decode_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TranscriptionChunkRow {
    pub job_id: String,
    pub record_id: String,
    pub chunk_index: i64,
    pub sample_start: i64,
    pub sample_end: i64,
    pub accept_start_ms: i64,
    pub accept_end_ms: i64,
    pub status: String,
    pub attempt_count: i64,
    pub result_json: Option<String>,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub decode_ms: Option<i64>,
    pub updated_at: String,
}

impl LibraryRepository {
    pub(crate) fn create_transcription_run(
        &self,
        run: NewTranscriptionRun,
    ) -> AppResult<TranscriptionRunRow> {
        let now = Utc::now().to_rfc3339();
        self.connect()?.execute(
            "INSERT INTO transcription_runs \
             (job_id, record_id, owner_token, lease_expires_at, heartbeat_at, cancel_requested_at, \
              input_fingerprint, plan_hash, engine, model, language, pipeline_version, \
              preprocessing_json, chunk_total, run_count, outcome, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?4, NULL, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 1, NULL, ?4, ?4)",
            params![
                run.job_id,
                run.record_id,
                run.owner_token,
                now,
                run.input_fingerprint,
                run.plan_hash,
                run.engine,
                run.model,
                run.language,
                run.pipeline_version,
                run.preprocessing_json,
                run.chunk_total as i64,
            ],
        )?;
        self.get_transcription_run(&run.job_id)
    }

    /// CAS 抢占 run：同一 owner 可续租；其他 owner 只能接管已过期或心跳停止的租约。
    pub(crate) fn claim_transcription_run(
        &self,
        job_id: &str,
        owner_token: &str,
    ) -> AppResult<Option<TranscriptionRunRow>> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let run = transaction
            .query_row(
                "SELECT job_id, record_id, owner_token, lease_expires_at, heartbeat_at, \
                 cancel_requested_at, input_fingerprint, plan_hash, engine, model, language, \
                 pipeline_version, preprocessing_json, chunk_total, run_count, outcome, \
                 created_at, updated_at FROM transcription_runs WHERE job_id = ?1",
                params![job_id],
                Self::map_transcription_run,
            )
            .optional()?;
        let Some(run) = run else {
            return Ok(None);
        };
        if run.cancel_requested_at.is_some() {
            return Ok(None);
        }
        let now = Utc::now();
        let lease_alive = run
            .lease_expires_at
            .as_deref()
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
            .is_some_and(|lease| lease.with_timezone(&Utc) > now);
        let heartbeat_alive = run
            .heartbeat_at
            .as_deref()
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
            .is_some_and(|heartbeat| heartbeat.with_timezone(&Utc) > now - chrono::Duration::seconds(20));
        if run.owner_token.as_deref() != Some(owner_token) && lease_alive && heartbeat_alive {
            return Ok(None);
        }
        let lease = (now + chrono::Duration::seconds(45)).to_rfc3339();
        transaction.execute(
            "UPDATE transcription_runs SET owner_token = ?2, lease_expires_at = ?3, \
             heartbeat_at = ?3, cancel_requested_at = NULL, run_count = run_count + 1, \
             updated_at = ?3 WHERE job_id = ?1",
            params![job_id, owner_token, lease],
        )?;
        let claimed = transaction
            .query_row(
                "SELECT job_id, record_id, owner_token, lease_expires_at, heartbeat_at, \
                 cancel_requested_at, input_fingerprint, plan_hash, engine, model, language, \
                 pipeline_version, preprocessing_json, chunk_total, run_count, outcome, \
                 created_at, updated_at FROM transcription_runs WHERE job_id = ?1",
                params![job_id],
                Self::map_transcription_run,
            )?;
        transaction.commit()?;
        Ok(Some(claimed))
    }

    pub(crate) fn request_transcription_run_stop(
        &self,
        job_id: &str,
    ) -> AppResult<()> {
        let now = Utc::now().to_rfc3339();
        self.connect()?.execute(
            "UPDATE transcription_runs SET cancel_requested_at = ?2, updated_at = ?2 WHERE job_id = ?1",
            params![job_id, now],
        )?;
        Ok(())
    }

    pub(crate) fn clear_transcription_run_stop(
        &self,
        job_id: &str,
        owner_token: &str,
    ) -> AppResult<bool> {
        let now = Utc::now().to_rfc3339();
        let affected = self.connect()?.execute(
            "UPDATE transcription_runs SET cancel_requested_at = NULL, updated_at = ?2 WHERE job_id = ?1 AND owner_token = ?3",
            params![job_id, now, owner_token],
        )?;
        Ok(affected > 0)
    }

    pub(crate) fn get_transcription_run(
        &self,
        job_id: &str,
    ) -> AppResult<TranscriptionRunRow> {
        self.connect()?
            .query_row(
                "SELECT job_id, record_id, owner_token, lease_expires_at, heartbeat_at, \
                 cancel_requested_at, input_fingerprint, plan_hash, engine, model, language, \
                 pipeline_version, preprocessing_json, chunk_total, run_count, outcome, \
                 created_at, updated_at FROM transcription_runs WHERE job_id = ?1",
                params![job_id],
                Self::map_transcription_run,
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound(format!("transcription run {job_id}")))
    }

    pub(crate) fn list_transcription_chunks(
        &self,
        job_id: &str,
    ) -> AppResult<Vec<TranscriptionChunkRow>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "SELECT job_id, record_id, chunk_index, sample_start, sample_end, accept_start_ms, \
             accept_end_ms, status, attempt_count, result_json, error_code, error_detail, \
             decode_ms, updated_at FROM transcription_chunks WHERE job_id = ?1 ORDER BY chunk_index",
        )?;
        let rows = statement
            .query_map(params![job_id], Self::map_transcription_chunk)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 只有当前 owner 才能写块。返回 false 表示租约已被接管或 owner 不匹配。
    pub(crate) fn save_transcription_chunk(
        &self,
        job_id: &str,
        owner_token: &str,
        chunk: ChunkCheckpoint,
    ) -> AppResult<bool> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let owner_matches: bool = transaction
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM transcription_runs WHERE job_id = ?1 AND owner_token = ?2)",
                params![job_id, owner_token],
                |row| row.get(0),
            )?;
        if !owner_matches {
            return Ok(false);
        }
        let record_id: String = transaction.query_row(
            "SELECT record_id FROM transcription_runs WHERE job_id = ?1",
            params![job_id],
            |row| row.get(0),
        )?;
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO transcription_chunks \
             (job_id, record_id, chunk_index, sample_start, sample_end, accept_start_ms, \
              accept_end_ms, status, attempt_count, result_json, error_code, error_detail, \
              decode_ms, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) \
             ON CONFLICT(job_id, chunk_index) DO UPDATE SET \
              sample_start=excluded.sample_start, sample_end=excluded.sample_end, \
              accept_start_ms=excluded.accept_start_ms, accept_end_ms=excluded.accept_end_ms, \
              status=excluded.status, attempt_count=excluded.attempt_count, \
              result_json=excluded.result_json, error_code=excluded.error_code, \
              error_detail=excluded.error_detail, decode_ms=excluded.decode_ms, updated_at=excluded.updated_at",
            params![
                job_id,
                record_id,
                chunk.chunk_index as i64,
                chunk.sample_start as i64,
                chunk.sample_end as i64,
                chunk.accept_start_ms,
                chunk.accept_end_ms,
                chunk.status,
                chunk.attempt_count,
                chunk.result_json,
                chunk.error_code,
                chunk.error_detail,
                chunk.decode_ms,
                now,
            ],
        )?;
        transaction.execute(
            "UPDATE transcription_runs SET heartbeat_at = ?2, updated_at = ?2 WHERE job_id = ?1 AND owner_token = ?3",
            params![job_id, now, owner_token],
        )?;
        transaction.commit()?;
        Ok(true)
    }

    pub(crate) fn update_transcription_run_preprocessing(
        &self,
        job_id: &str,
        owner_token: &str,
        preprocessing_json: &str,
    ) -> AppResult<bool> {
        let now = Utc::now().to_rfc3339();
        let affected = self.connect()?.execute(
            "UPDATE transcription_runs SET preprocessing_json = ?2, updated_at = ?3 WHERE job_id = ?1 AND owner_token = ?4",
            params![job_id, preprocessing_json, now, owner_token],
        )?;
        Ok(affected > 0)
    }

    pub(crate) fn complete_transcription_without_speech(
        &self,
        job_id: &str,
        owner_token: &str,
    ) -> AppResult<bool> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let record_id: Option<String> = transaction
            .query_row(
                "SELECT record_id FROM transcription_runs WHERE job_id = ?1 AND owner_token = ?2",
                params![job_id, owner_token],
                |row| row.get(0),
            )
            .optional()?;
        let Some(record_id) = record_id else {
            return Ok(false);
        };
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "UPDATE processing_jobs SET status = 'completed', last_error = NULL, stage = 'completed', updated_at = ?2 WHERE id = ?1",
            params![job_id, now],
        )?;
        transaction.execute(
            "UPDATE records SET processing_status = 'completed', updated_at = ?2 WHERE id = ?1",
            params![record_id, now],
        )?;
        transaction.execute(
            "UPDATE transcription_runs SET outcome = 'no_speech', updated_at = ?2 WHERE job_id = ?1",
            params![job_id, now],
        )?;
        transaction.commit()?;
        Ok(true)
    }

    pub(crate) fn touch_transcription_run(
        &self,
        job_id: &str,
        owner_token: &str,
    ) -> AppResult<bool> {
        let now = Utc::now();
        let lease = (now + chrono::Duration::seconds(45)).to_rfc3339();
        let affected = self.connect()?.execute(
            "UPDATE transcription_runs SET heartbeat_at = ?2, lease_expires_at = ?3, updated_at = ?2 WHERE job_id = ?1 AND owner_token = ?4",
            params![job_id, now.to_rfc3339(), lease, owner_token],
        )?;
        Ok(affected > 0)
    }

    /// 最终发布：逐字稿、job、record 与 run outcome 在同一事务内提交。
    /// 调用方负责把已提交块重放为最终 segments；这里只做租约、覆盖率和终态校验。
    pub(crate) fn publish_transcription_run(
        &self,
        job_id: &str,
        owner_token: &str,
        segments: &[TranscriptSegmentInput],
    ) -> AppResult<(TranscriptVersion, Vec<TranscriptSegment>)> {
        if segments.is_empty() {
            return Err(AppError::Invalid("逐字稿不能没有片段".into()));
        }
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let run = transaction
            .query_row(
                "SELECT job_id, record_id, owner_token, lease_expires_at, heartbeat_at, \
                 cancel_requested_at, input_fingerprint, plan_hash, engine, model, language, \
                 pipeline_version, preprocessing_json, chunk_total, run_count, outcome, \
                 created_at, updated_at FROM transcription_runs WHERE job_id = ?1",
                params![job_id],
                Self::map_transcription_run,
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound(format!("transcription run {job_id}")))?;
        if run.owner_token.as_deref() != Some(owner_token) {
            return Err(AppError::Invalid("转写任务已由其他实例接管".into()));
        }
        let (speech_chunks, completed_chunks): (i64, i64) = transaction.query_row(
            "SELECT \
             SUM(CASE WHEN status != 'silent' THEN 1 ELSE 0 END), \
             SUM(CASE WHEN status = 'completed' THEN 1 ELSE 0 END) \
             FROM transcription_chunks WHERE job_id = ?1",
            params![job_id],
            |row| Ok((row.get::<_, Option<i64>>(0)?.unwrap_or(0), row.get::<_, Option<i64>>(1)?.unwrap_or(0))),
        )?;
        if speech_chunks == 0 {
            return Err(AppError::Invalid("未检测到人声".into()));
        }
        if completed_chunks * 10_000 < speech_chunks * PUBLISH_MIN_COVERAGE_BPS {
            return Err(AppError::Invalid(format!(
                "可用语音内容覆盖率不足（{}/{}），已保留检查点，可继续重试",
                completed_chunks, speech_chunks
            )));
        }
        let saved = Self::insert_transcript_version_and_segments(
            &transaction,
            &run.record_id,
            &run.engine,
            &run.model,
            &run.language,
            &run.pipeline_version,
            &run.preprocessing_json,
            segments,
        )?;
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "UPDATE processing_jobs SET status = 'completed', last_error = NULL, stage = 'completed', updated_at = ?2 WHERE id = ?1",
            params![job_id, now],
        )?;
        transaction.execute(
            "UPDATE records SET processing_status = 'completed', updated_at = ?2 WHERE id = ?1",
            params![run.record_id, now],
        )?;
        transaction.execute(
            "UPDATE transcription_runs SET outcome = 'completed', updated_at = ?2 WHERE job_id = ?1",
            params![job_id, now],
        )?;
        transaction.commit()?;
        Ok(saved)
    }

    fn map_transcription_run(row: &Row<'_>) -> rusqlite::Result<TranscriptionRunRow> {
        Ok(TranscriptionRunRow {
            job_id: row.get(0)?,
            record_id: row.get(1)?,
            owner_token: row.get(2)?,
            lease_expires_at: row.get(3)?,
            heartbeat_at: row.get(4)?,
            cancel_requested_at: row.get(5)?,
            input_fingerprint: row.get(6)?,
            plan_hash: row.get(7)?,
            engine: row.get(8)?,
            model: row.get(9)?,
            language: row.get(10)?,
            pipeline_version: row.get(11)?,
            preprocessing_json: row.get(12)?,
            chunk_total: row.get(13)?,
            run_count: row.get(14)?,
            outcome: row.get(15)?,
            created_at: row.get(16)?,
            updated_at: row.get(17)?,
        })
    }

    fn map_transcription_chunk(row: &Row<'_>) -> rusqlite::Result<TranscriptionChunkRow> {
        Ok(TranscriptionChunkRow {
            job_id: row.get(0)?,
            record_id: row.get(1)?,
            chunk_index: row.get(2)?,
            sample_start: row.get(3)?,
            sample_end: row.get(4)?,
            accept_start_ms: row.get(5)?,
            accept_end_ms: row.get(6)?,
            status: row.get(7)?,
            attempt_count: row.get(8)?,
            result_json: row.get(9)?,
            error_code: row.get(10)?,
            error_detail: row.get(11)?,
            decode_ms: row.get(12)?,
            updated_at: row.get(13)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::ManagedLibrary;

    fn fixture(label: &str) -> (ManagedLibrary, String, String) {
        let root = std::env::temp_dir().join(format!("transcription-run-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let audio = root.join("audio.wav");
        std::fs::write(&audio, [0_u8; 1024]).unwrap();
        let library = ManagedLibrary::open(&root).unwrap();
        let record = library
            .repository()
            .create_record(label, None, &audio, label, 120_000)
            .unwrap();
        let job = library.repository().create_job(&record.id, "transcribe").unwrap();
        let run = library
            .repository()
            .create_transcription_run(NewTranscriptionRun {
                job_id: job.id.clone(),
                record_id: record.id.clone(),
                owner_token: "owner-a".into(),
                input_fingerprint: "audio-a".into(),
                plan_hash: "plan-a".into(),
                engine: "sensevoice".into(),
                model: "small".into(),
                language: "zh".into(),
                pipeline_version: "v1".into(),
                preprocessing_json: "{}".into(),
                chunk_total: 2,
            })
            .unwrap();
        (library, job.id, run.record_id)
    }

    fn chunk(index: usize, status: &str) -> ChunkCheckpoint {
        ChunkCheckpoint {
            chunk_index: index,
            sample_start: index * 16_000,
            sample_end: (index + 1) * 16_000,
            accept_start_ms: index as i64 * 1_000,
            accept_end_ms: (index as i64 + 1) * 1_000,
            status: status.into(),
            attempt_count: 1,
            result_json: (status == "completed").then(|| "[]".to_owned()),
            error_code: None,
            error_detail: None,
            decode_ms: Some(10),
        }
    }

    #[test]
    fn recovery_does_not_misclassify_a_live_lease() {
        let (library, job_id, record_id) = fixture("live-lease");
        let repository = library.repository();
        repository
            .update_job_status(&job_id, "transcribing", None)
            .unwrap();
        repository
            .update_record_status(&record_id, "transcribing")
            .unwrap();
        repository.touch_transcription_run(&job_id, "owner-a").unwrap();
        assert_eq!(repository.recover_interrupted_processing_jobs().unwrap(), 0);
        assert_eq!(repository.get_job(&job_id).unwrap().status, "transcribing");
        assert_eq!(repository.get_record(&record_id).unwrap().status, "transcribing");
    }

    #[test]
    fn lease_claim_rejects_a_second_live_owner() {
        let (library, job_id, _) = fixture("lease");
        let repository = library.repository();
        let first = repository
            .claim_transcription_run(&job_id, "owner-a")
            .unwrap()
            .unwrap();
        assert_eq!(first.run_count, 2);
        assert!(repository
            .claim_transcription_run(&job_id, "owner-b")
            .unwrap()
            .is_none());
        repository.request_transcription_run_stop(&job_id).unwrap();
        assert!(repository
            .claim_transcription_run(&job_id, "owner-a")
            .unwrap()
            .is_none());
        assert!(repository
            .clear_transcription_run_stop(&job_id, "owner-a")
            .unwrap());
        assert!(repository
            .claim_transcription_run(&job_id, "owner-a")
            .unwrap()
            .is_some());
    }

    #[test]
    fn checkpoints_require_the_current_owner_and_publish_atomically() {
        let (library, job_id, record_id) = fixture("owner");
        let repository = library.repository();
        assert!(!repository
            .save_transcription_chunk(&job_id, "owner-b", chunk(0, "completed"))
            .unwrap());
        assert!(repository
            .save_transcription_chunk(&job_id, "owner-a", chunk(0, "completed"))
            .unwrap());
        assert!(repository
            .save_transcription_chunk(&job_id, "owner-a", chunk(1, "silent"))
            .unwrap());
        assert_eq!(repository.list_transcription_chunks(&job_id).unwrap().len(), 2);

        let (_, segments) = repository
            .publish_transcription_run(
                &job_id,
                "owner-a",
                &[crate::types::TranscriptSegmentInput {
                    start_ms: 0,
                    end_ms: 1_000,
                    speaker_label: None,
                    original_text: "已经保存的逐字稿".into(),
                }],
            )
            .unwrap();
        assert_eq!(segments.len(), 1);
        assert_eq!(repository.get_job(&job_id).unwrap().status, "completed");
        assert_eq!(repository.get_record(&record_id).unwrap().status, "completed");
        assert_eq!(
            repository.get_transcription_run(&job_id).unwrap().outcome.as_deref(),
            Some("completed")
        );
    }

    #[test]
    fn low_coverage_does_not_publish_a_partial_transcript() {
        let (library, job_id, _) = fixture("coverage");
        let repository = library.repository();
        repository
            .save_transcription_chunk(&job_id, "owner-a", chunk(0, "completed"))
            .unwrap();
        repository
            .save_transcription_chunk(&job_id, "owner-a", chunk(1, "failed"))
            .unwrap();
        let result = repository.publish_transcription_run(
            &job_id,
            "owner-a",
            &[crate::types::TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "只有一半".into(),
            }],
        );
        assert!(result.is_err());
        assert!(repository
            .list_transcript_segments(&repository.get_transcription_run(&job_id).unwrap().record_id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn deleting_a_record_cascades_to_runs_and_chunks() {
        let (library, job_id, record_id) = fixture("cascade");
        library
            .repository()
            .save_transcription_chunk(&job_id, "owner-a", chunk(0, "completed"))
            .unwrap();
        library.repository().delete_record(&record_id).unwrap();
        assert!(library.repository().get_transcription_run(&job_id).is_err());
        assert!(library.repository().list_transcription_chunks(&job_id).unwrap().is_empty());
    }
}
