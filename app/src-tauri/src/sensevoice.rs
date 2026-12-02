use crate::error::{AppError, AppResult};
use crate::whisper::WhisperSegment;
use std::path::{Path, PathBuf};

pub const SENSEVOICE_MODEL_FILE: &str = "model.int8.onnx";
pub const SENSEVOICE_TOKENS_FILE: &str = "tokens.txt";
pub const SENSEVOICE_MODEL_BYTES: u64 = 239_233_841;
pub const SENSEVOICE_MODEL_SHA256: &str =
    "c71f0ce00bec95b07744e116345e33d8cbbe08cef896382cf907bf4b51a2cd51";
pub const SENSEVOICE_TOKENS_BYTES: u64 = 315_894;
pub const SENSEVOICE_TOKENS_SHA256: &str =
    "f449eb28dc567533d7fa59be34e2abca8784f771850c78a47fb731a31429a1dc";
pub const SENSEVOICE_MODEL_URL: &str =
    "https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/main/model.int8.onnx";
pub const SENSEVOICE_TOKENS_URL: &str =
    "https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/main/tokens.txt";
/// 免登录镜像：国内直连 HuggingFace 超时时优先尝试。
pub const SENSEVOICE_MODEL_MIRROR_URL: &str =
    "https://hf-mirror.com/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/main/model.int8.onnx";
pub const SENSEVOICE_TOKENS_MIRROR_URL: &str =
    "https://hf-mirror.com/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/main/tokens.txt";

pub fn model_dir(library_root: &Path) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ECHO_SENSEVOICE_MODEL_DIR") {
        let path = PathBuf::from(path);
        if is_model_dir(&path) {
            return Some(path);
        }
    }
    let path = library_root.join("models").join("sensevoice");
    is_model_dir(&path).then_some(path)
}

fn is_model_dir(path: &Path) -> bool {
    path.join(SENSEVOICE_MODEL_FILE).is_file() && path.join(SENSEVOICE_TOKENS_FILE).is_file()
}

pub struct SenseVoiceSession {
    recognizer: sherpa_onnx::OfflineRecognizer,
}

impl SenseVoiceSession {
    pub fn load(dir: &Path) -> AppResult<Self> {
        let mut config = sherpa_onnx::OfflineRecognizerConfig::default();
        config.model_config.sense_voice = sherpa_onnx::OfflineSenseVoiceModelConfig {
            model: Some(dir.join(SENSEVOICE_MODEL_FILE).to_string_lossy().to_string()),
            language: Some("auto".into()),
            use_itn: true,
        };
        config.model_config.tokens =
            Some(dir.join(SENSEVOICE_TOKENS_FILE).to_string_lossy().to_string());
        config.model_config.num_threads = 4;
        config.decoding_method = Some("greedy_search".into());
        let recognizer = sherpa_onnx::OfflineRecognizer::create(&config)
            .ok_or_else(|| AppError::Import("SenseVoice 模型加载失败".into()))?;
        Ok(Self { recognizer })
    }

    pub fn transcribe(&self, samples: &[f32]) -> AppResult<Vec<WhisperSegment>> {
        let stream = self.recognizer.create_stream();
        stream.accept_waveform(16_000, samples);
        self.recognizer.decode(&stream);
        let result = stream
            .get_result()
            .ok_or_else(|| AppError::Import("SenseVoice 没有返回结果".into()))?;
        let text = result.text.trim();
        if text.is_empty() {
            return Ok(Vec::new());
        }
        let timestamps = result.timestamps.ok_or_else(|| {
            AppError::Import("SenseVoice 没有返回时间戳，已改用 Whisper 回退".into())
        })?;
        if timestamps.len() != result.tokens.len() {
            return Err(AppError::Import(
                "SenseVoice 时间戳与 token 数量不一致，已改用 Whisper 回退".into(),
            ));
        }
        let chunk_duration_ms = samples.len() as i64 * 1_000 / 16_000;
        let mut segments = Vec::new();
        let mut text = String::new();
        let mut start_ms = 0_i64;
        let mut last_end_ms = 0_i64;
        for (token, timestamp) in result.tokens.iter().zip(timestamps.iter()) {
            let piece = token.replace('▁', " ");
            let piece = piece.trim();
            if piece.is_empty() || is_special_token(piece) {
                continue;
            }
            let token_ms = (timestamp * 1000.0).round() as i64;
            if text.is_empty() {
                start_ms = token_ms;
            }
            text.push_str(piece);
            last_end_ms = token_ms.max(last_end_ms);
            let ends_sentence = matches!(
                text.chars().last(),
                Some('。' | '！' | '？' | '；' | '，' | ',' | '.' | '!' | '?')
            );
            if ends_sentence || text.chars().count() >= 40 || last_end_ms - start_ms >= 15_000 {
                push_segment(&mut segments, &mut text, start_ms, last_end_ms, chunk_duration_ms);
            }
        }
        push_segment(
            &mut segments,
            &mut text,
            start_ms,
            last_end_ms,
            chunk_duration_ms,
        );
        Ok(segments)
    }
}

fn is_special_token(token: &str) -> bool {
    token.starts_with("<|") && token.ends_with("|>")
}

fn push_segment(
    segments: &mut Vec<WhisperSegment>,
    text: &mut String,
    start_ms: i64,
    end_ms: i64,
    chunk_duration_ms: i64,
) {
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        let start = start_ms.clamp(0, chunk_duration_ms);
        let end = end_ms.max(start).clamp(start, chunk_duration_ms);
        segments.push(WhisperSegment {
            start_ms: start,
            end_ms: end,
            text: trimmed.to_owned(),
        });
    }
    text.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_tokens_are_filtered() {
        assert!(is_special_token("<|zh|>"));
        assert!(is_special_token("<|HAPPY|>"));
        assert!(!is_special_token("你好"));
    }

    #[test]
    fn segment_timestamps_are_clamped_to_chunk() {
        let mut segments = Vec::new();
        let mut text = "你好".to_string();
        push_segment(&mut segments, &mut text, -10, 2_000, 1_000);
        assert_eq!(segments[0].start_ms, 0);
        assert_eq!(segments[0].end_ms, 1_000);
    }
}
