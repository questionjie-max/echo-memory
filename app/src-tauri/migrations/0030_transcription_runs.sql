-- v1.5：本地转写块检查点。只新增子表，不重建 records / processing_jobs /
-- transcript_versions / transcript_segments，避免历史 FK 级联事故。

CREATE TABLE IF NOT EXISTS transcription_runs (
    job_id TEXT PRIMARY KEY REFERENCES processing_jobs(id) ON DELETE CASCADE,
    record_id TEXT NOT NULL REFERENCES records(id) ON DELETE CASCADE,
    owner_token TEXT,
    lease_expires_at TEXT,
    heartbeat_at TEXT,
    cancel_requested_at TEXT,
    input_fingerprint TEXT NOT NULL,
    plan_hash TEXT NOT NULL,
    engine TEXT NOT NULL,
    model TEXT NOT NULL,
    language TEXT NOT NULL,
    pipeline_version TEXT NOT NULL,
    preprocessing_json TEXT NOT NULL DEFAULT '{}',
    chunk_total INTEGER NOT NULL DEFAULT 0,
    run_count INTEGER NOT NULL DEFAULT 0,
    outcome TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS transcription_chunks (
    job_id TEXT NOT NULL REFERENCES processing_jobs(id) ON DELETE CASCADE,
    record_id TEXT NOT NULL REFERENCES records(id) ON DELETE CASCADE,
    chunk_index INTEGER NOT NULL,
    sample_start INTEGER NOT NULL,
    sample_end INTEGER NOT NULL,
    accept_start_ms INTEGER NOT NULL,
    accept_end_ms INTEGER NOT NULL,
    status TEXT NOT NULL,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    result_json TEXT,
    error_code TEXT,
    error_detail TEXT,
    decode_ms INTEGER,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (job_id, chunk_index)
);

CREATE INDEX IF NOT EXISTS transcription_runs_record_idx
    ON transcription_runs(record_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS transcription_runs_lease_idx
    ON transcription_runs(lease_expires_at);
CREATE INDEX IF NOT EXISTS transcription_chunks_record_idx
    ON transcription_chunks(record_id, chunk_index);
