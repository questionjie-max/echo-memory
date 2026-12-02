use std::io::Write;
use std::path::PathBuf;

/// ASR 脱敏诊断日志：只记录任务、引擎、阶段、块数与错误码，
/// 永不写转写文本、音频内容或凭据。
pub fn log_event(record_id: &str, job_id: &str, event: &str, detail: serde_json::Value) {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let dir = PathBuf::from(home).join("Library/Logs/回声记忆");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let line = serde_json::json!({
        "at": chrono::Utc::now().to_rfc3339(),
        "recordId": record_id,
        "jobId": job_id,
        "event": event,
        "detail": detail,
    });
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("asr.log"))
    {
        let _ = writeln!(file, "{line}");
    }
}
