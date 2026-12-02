//! Opt-in SenseVoice regression: real model + real short audio.

use echo_memory_lib::commands::transcribe_with_library;
use echo_memory_lib::library::ManagedLibrary;
use std::path::PathBuf;

#[test]
#[ignore = "requires ECHO_SENSEVOICE_MODEL_DIR and ECHO_TEST_AUDIO"]
fn sensevoice_transcribes_with_monotonic_timestamps() {
    let model_dir = PathBuf::from(
        std::env::var("ECHO_SENSEVOICE_MODEL_DIR").expect("ECHO_SENSEVOICE_MODEL_DIR is required"),
    );
    let source =
        PathBuf::from(std::env::var("ECHO_TEST_AUDIO").expect("ECHO_TEST_AUDIO is required"));
    let root = std::env::temp_dir().join(format!(
        "echo-memory-sensevoice-e2e-{}",
        uuid::Uuid::new_v4()
    ));
    let library = ManagedLibrary::open(&root).unwrap();
    let repository = library.repository();
    repository
        .set_setting_value("transcription_engine", "sensevoice")
        .unwrap();
    // Adapter resolves the model through the same env var in this opt-in test.
    std::env::set_var("ECHO_SENSEVOICE_MODEL_DIR", &model_dir);
    let imported = library.import_audio(&source, None, false).unwrap();

    transcribe_with_library(&library, &imported.record_id).unwrap();

    let segments = repository
        .list_transcript_segments(&imported.record_id)
        .unwrap();
    assert!(!segments.is_empty());
    assert!(segments
        .iter()
        .all(|segment| segment.end_ms >= segment.start_ms && segment.original_text.trim().len() > 0));
    assert!(segments
        .windows(2)
        .all(|pair| pair[1].start_ms >= pair[0].start_ms));
    let version = repository.latest_transcript_version(&imported.record_id).unwrap();
    assert_eq!(version.provider, "sensevoice");
    assert_eq!(version.pipeline_version, "sensevoice-v1");
    let _ = std::fs::remove_dir_all(root);
}
