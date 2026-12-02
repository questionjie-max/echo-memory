//! 仓库层集成测试（M1a）：覆盖 projects / records / processing_jobs 全量 CRUD。

use echo_memory_lib::analysis::{AnalysisDraft, AnalysisItemDraft};
use echo_memory_lib::db::repository::LibraryRepository;
use echo_memory_lib::error::AppError;
use echo_memory_lib::types::{
    EvolutionItem, KnowledgeChunkInput, KnowledgeIndexStatus, MemoryGenerationStatus, MemoryScope,
    MemorySnapshotResult, MemoryViewKind, TemplateSection, TranscriptSegmentInput,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn database_path() -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let directory = std::env::temp_dir().join("echo_memory_repository_tests");
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("repo_{n}.db"));
    let _ = std::fs::remove_file(&path);
    path
}

fn cited_draft(segment_id: &str, quote: &str) -> AnalysisDraft {
    AnalysisDraft {
        summary: "这是一段足够完整的测试摘要，用于验证知识记忆生命周期。".into(),
        key_points: vec![AnalysisItemDraft {
            owner: None,
            text: "记录包含可复用结论".into(),
            citation_segment_ids: vec![segment_id.into()],
            quote_text: quote.into(),
            start_ms: Some(0),
            end_ms: Some(1_000),
        }],
        decisions: vec![],
        action_items: vec![AnalysisItemDraft {
            owner: None,
            text: "跟进结论".into(),
            citation_segment_ids: vec![segment_id.into()],
            quote_text: quote.into(),
            start_ms: Some(0),
            end_ms: Some(1_000),
        }],
        open_questions: vec![],
        custom_sections: vec![],
        chapters: vec![],
        highlights: vec![],
        quality_warning: None,
        quality_severity: None,
    }
}

#[test]
fn project_and_record_round_trip_by_hash() {
    let repo = LibraryRepository::new(database_path()).unwrap();
    let project = repo.create_project("Alpha").unwrap();
    let record = repo
        .create_record(
            "访谈录音",
            Some(&project.id),
            Path::new("audio/2026/07/interview.m4a"),
            "abc123",
            42_000,
        )
        .unwrap();

    assert_eq!(repo.list_projects().unwrap().len(), 1);
    let found = repo.find_record_by_hash("abc123").unwrap().unwrap();
    assert_eq!(found.id, record.id);
    assert_eq!(found.project_id.as_deref(), Some(project.id.as_str()));
}

#[test]
fn transcript_keeps_original_text_when_editing() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "访谈录音",
            None,
            std::path::Path::new("audio/2026/07/interview.m4a"),
            "transcript-hash",
            42_000,
        )
        .unwrap();
    let (_, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "base",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "原始逐字稿".into(),
            }],
        )
        .unwrap();
    let updated = repository
        .update_segment_text(&segments[0].id, Some("用户修订文本"))
        .unwrap();
    assert_eq!(updated.original_text, "原始逐字稿");
    assert_eq!(updated.edited_text.as_deref(), Some("用户修订文本"));
}

#[test]
fn transcript_changes_stale_analysis_and_remove_derived_items() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "知识生命周期",
            None,
            Path::new("audio/stale.wav"),
            "stale-hash",
            1_000,
        )
        .unwrap();
    let (version, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "small",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "确认采用本地知识库".into(),
            }],
        )
        .unwrap();
    repository
        .save_analysis(
            &record.id,
            &version.id,
            "qwen",
            &cited_draft(&segments[0].id, "确认采用本地知识库"),
        )
        .unwrap();
    assert_eq!(repository.list_action_items(None, None).unwrap().len(), 1);

    repository
        .update_segment_text(&segments[0].id, Some("确认采用纯本地知识库"))
        .unwrap();
    assert_eq!(
        repository
            .latest_analysis(&record.id)
            .unwrap()
            .unwrap()
            .status,
        "stale"
    );
    assert!(repository.list_action_items(None, None).unwrap().is_empty());
    assert_eq!(
        repository
            .get_record(&record.id)
            .unwrap()
            .analysis_status
            .as_deref(),
        Some("stale")
    );

    repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "small-v2",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "新版本逐字稿".into(),
            }],
        )
        .unwrap();
    assert_eq!(
        repository.list_transcript_segments(&record.id).unwrap()[0].original_text,
        "新版本逐字稿"
    );
}

#[test]
fn llm_correction_updates_text_and_stales_everything_derived() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let project = repository.create_project("校对").unwrap();
    let record = repository
        .create_record(
            "校对录音",
            Some(&project.id),
            Path::new("audio/corrected.wav"),
            "corrected-hash",
            1_000,
        )
        .unwrap();
    let (version, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "small",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "确认采用本地知识库".into(),
            }],
        )
        .unwrap();
    repository
        .save_analysis(
            &record.id,
            &version.id,
            "qwen",
            &cited_draft(&segments[0].id, "确认采用本地知识库"),
        )
        .unwrap();
    repository
        .replace_knowledge_chunks(
            &record.id,
            &[KnowledgeChunkInput {
                id: "chunk-1".into(),
                record_id: record.id.clone(),
                project_id: Some(project.id.clone()),
                transcript_version_id: version.id.clone(),
                segment_ids: vec![segments[0].id.clone()],
                body: "确认采用本地知识库".into(),
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                content_hash: "hash".into(),
                embedding_model: "embedding-test".into(),
                embedding: vec![0.1, 0.2],
            }],
        )
        .unwrap();

    let changed = repository
        .set_segment_normalized_texts(
            &record.id,
            &[
                (segments[0].id.clone(), "确认采用纯本地知识库".into()),
                ("不存在的片段".into(), "无效写入".into()),
            ],
        )
        .unwrap();
    // 只统计真正命中的行，无效 id 不能算进校对数。
    assert_eq!(changed, 1);

    let updated = repository.list_transcript_segments(&record.id).unwrap();
    assert_eq!(
        updated[0].normalized_text.as_deref(),
        Some("确认采用纯本地知识库")
    );
    assert_eq!(
        updated[0].normalization_version.as_deref(),
        Some("llm-corrected-v1")
    );
    assert_eq!(updated[0].original_text, "确认采用本地知识库");

    // 文本变了，分析结论与知识索引都不能再用旧的。
    assert_eq!(
        repository
            .latest_analysis(&record.id)
            .unwrap()
            .unwrap()
            .status,
        "stale"
    );
    assert!(repository.list_action_items(None, None).unwrap().is_empty());
    assert!(repository
        .list_knowledge_chunks(Some(&project.id), false, "embedding-test")
        .unwrap()
        .is_empty());

    // 空的校对列表什么都不动，不该把已完成的索引判脏。
    repository
        .save_analysis(
            &record.id,
            &version.id,
            "qwen",
            &cited_draft(&segments[0].id, "确认采用纯本地知识库"),
        )
        .unwrap();
    assert_eq!(
        repository
            .set_segment_normalized_texts(&record.id, &[])
            .unwrap(),
        0
    );
    assert_eq!(
        repository
            .latest_analysis(&record.id)
            .unwrap()
            .unwrap()
            .status,
        "completed"
    );
}

#[test]
fn custom_template_snapshot_survives_template_deletion() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    assert!(repository
        .update_analysis_template("builtin-standard", "修改", "", "修改", &[])
        .is_err());
    let template = repository
        .create_analysis_template(
            "洞察模板",
            "验证历史快照",
            "提取可复用洞察",
            &[TemplateSection {
                key: "insights".into(),
                title: "额外洞察".into(),
                format: "list".into(),
                instruction: "提取证据".into(),
            }],
        )
        .unwrap();
    let record = repository
        .create_record(
            "模板测试",
            None,
            Path::new("audio/template.wav"),
            "template-hash",
            1_000,
        )
        .unwrap();
    repository
        .set_record_analysis_template(&record.id, &template.id)
        .unwrap();
    let (version, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "small",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "保留模板快照".into(),
            }],
        )
        .unwrap();
    let stored = repository
        .save_analysis_with_template(
            &record.id,
            &version.id,
            "qwen",
            &cited_draft(&segments[0].id, "保留模板快照"),
            &template,
        )
        .unwrap();
    repository.delete_analysis_template(&template.id).unwrap();
    assert!(repository.get_analysis_template(&template.id).is_err());
    assert!(stored.template_snapshot_json.contains("洞察模板"));
    assert!(repository
        .get_analysis(&stored.id)
        .unwrap()
        .template_snapshot_json
        .contains("额外洞察"));
    assert_eq!(
        repository
            .get_record(&record.id)
            .unwrap()
            .analysis_template_id
            .as_deref(),
        Some("builtin-standard")
    );
}

#[test]
fn knowledge_vectors_round_trip_and_follow_scope() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let project = repository.create_project("向量知识库").unwrap();
    let record = repository
        .create_record(
            "向量测试",
            Some(&project.id),
            Path::new("audio/vector.wav"),
            "vector-hash",
            1_000,
        )
        .unwrap();
    let (version, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "small",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: Some("发言人".into()),
                original_text: "向量内容".into(),
            }],
        )
        .unwrap();
    repository
        .replace_knowledge_chunks(
            &record.id,
            &[KnowledgeChunkInput {
                id: "chunk-1".into(),
                record_id: record.id.clone(),
                project_id: Some(project.id.clone()),
                transcript_version_id: version.id,
                segment_ids: vec![segments[0].id.clone()],
                body: "发言人：向量内容".into(),
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: Some("发言人".into()),
                content_hash: "hash".into(),
                embedding_model: "embedding-test".into(),
                embedding: vec![0.25, -0.5, 1.0],
            }],
        )
        .unwrap();
    let chunks = repository
        .list_knowledge_chunks(Some(&project.id), false, "embedding-test")
        .unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].embedding, vec![0.25, -0.5, 1.0]);
    assert!(repository
        .list_knowledge_chunks(None, true, "embedding-test")
        .unwrap()
        .is_empty());

    repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "small-v2",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "新版本内容".into(),
            }],
        )
        .unwrap();
    assert!(repository
        .list_knowledge_chunks(Some(&project.id), false, "embedding-test")
        .unwrap()
        .is_empty());
}

#[test]
fn knowledge_index_counts_and_search_cover_more_than_twenty_records() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let project = repository.create_project("规模测试").unwrap();
    for index in 0..21 {
        let record = repository
            .create_record(
                &format!("知识记忆记录 {index}"),
                Some(&project.id),
                Path::new("audio/scale.wav"),
                &format!("scale-hash-{index}"),
                1_000,
            )
            .unwrap();
        let (version, segments) = repository
            .save_transcript(
                &record.id,
                "whisper.cpp",
                "small",
                &[TranscriptSegmentInput {
                    start_ms: 0,
                    end_ms: 1_000,
                    speaker_label: None,
                    original_text: format!("知识记忆验证内容 {index}"),
                }],
            )
            .unwrap();
        repository
            .replace_knowledge_chunks(
                &record.id,
                &[KnowledgeChunkInput {
                    id: format!("scale-chunk-{index}"),
                    record_id: record.id.clone(),
                    project_id: Some(project.id.clone()),
                    transcript_version_id: version.id,
                    segment_ids: vec![segments[0].id.clone()],
                    body: format!("知识记忆验证内容 {index}"),
                    start_ms: 0,
                    end_ms: 1_000,
                    speaker_label: None,
                    content_hash: format!("content-{index}"),
                    embedding_model: "embedding-test".into(),
                    embedding: vec![index as f32, 1.0],
                }],
            )
            .unwrap();
    }
    repository
        .save_knowledge_index_status(&KnowledgeIndexStatus {
            scope_key: format!("project:{}", project.id),
            status: "stale".into(),
            total_records: 0,
            processed_records: 0,
            chunk_count: 0,
            embedding_model: "embedding-test".into(),
            last_error: None,
            updated_at: "2026-01-01".into(),
        })
        .unwrap();
    repository
        .refresh_knowledge_index_counts("embedding-test")
        .unwrap();
    let status = repository
        .get_knowledge_index_status(&format!("project:{}", project.id), "embedding-test")
        .unwrap();
    assert_eq!(status.status, "completed");
    assert_eq!(status.processed_records, 21);
    assert_eq!(status.chunk_count, 21);
    let started = std::time::Instant::now();
    let result_record_ids = repository
        .search("知识记忆", Some(&project.id), false, 50)
        .unwrap()
        .into_iter()
        .map(|result| result.record_id)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(result_record_ids.len(), 21);
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn transcript_reads_and_indexes_only_latest_completed_version() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "版本测试",
            None,
            Path::new("audio/version.wav"),
            "version-hash",
            1_000,
        )
        .unwrap();
    repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "old",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 500,
                speaker_label: None,
                original_text: "旧版本内容".into(),
            }],
        )
        .unwrap();
    repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "new",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 500,
                speaker_label: None,
                original_text: "最新版本内容".into(),
            }],
        )
        .unwrap();

    let segments = repository.list_transcript_segments(&record.id).unwrap();
    assert_eq!(segments.len(), 1);
    assert_eq!(segments[0].original_text, "最新版本内容");
    assert!(repository
        .search("旧版本", None, false, 10)
        .unwrap()
        .is_empty());
    assert_eq!(
        repository
            .search("最新版本", None, false, 10)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn fts_updates_after_transcript_edit() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "产品讨论",
            None,
            Path::new("audio/demo.wav"),
            "fts-hash",
            1000,
        )
        .unwrap();
    let (_, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "base",
            &[TranscriptSegmentInput {
                start_ms: 10,
                end_ms: 20,
                speaker_label: None,
                original_text: "旧的决策内容".into(),
            }],
        )
        .unwrap();
    assert_eq!(
        repository.search("旧的决", None, false, 10).unwrap().len(),
        1
    );
    repository
        .update_segment_text(&segments[0].id, Some("新的桌面决策"))
        .unwrap();
    assert!(repository
        .search("旧的决", None, false, 10)
        .unwrap()
        .is_empty());
    let results = repository.search("桌面决", None, false, 10).unwrap();
    assert_eq!(results[0].record_id, record.id);
    assert_eq!(results[0].start_ms, Some(10));
}

#[test]
fn renaming_record_updates_every_search_row() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "旧录音标题",
            None,
            Path::new("audio/rename.wav"),
            "rename-hash",
            1_000,
        )
        .unwrap();
    repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "base",
            &[TranscriptSegmentInput {
                start_ms: 10,
                end_ms: 20,
                speaker_label: None,
                original_text: "标题同步测试内容".into(),
            }],
        )
        .unwrap();

    let updated = repository
        .update_record_title(&record.id, "新录音标题")
        .unwrap();
    assert_eq!(updated.title, "新录音标题");
    assert!(repository
        .search("旧录音标题", None, false, 10)
        .unwrap()
        .is_empty());
    let results = repository.search("新录音标题", None, false, 10).unwrap();
    assert!(results.len() >= 2, "标题和逐字稿索引行都应更新");
    assert!(results.iter().all(|result| result.title == "新录音标题"));
}

#[test]
fn analysis_persists_citations_and_action_items() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record("讨论", None, Path::new("audio/a.wav"), "analysis-hash", 1)
        .unwrap();
    let (version, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "base",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1,
                speaker_label: None,
                original_text: "决定使用桌面应用".into(),
            }],
        )
        .unwrap();
    let draft = AnalysisDraft {
        summary: "摘要".into(),
        key_points: vec![],
        decisions: vec![AnalysisItemDraft {
            owner: None,
            text: "采用桌面应用".into(),
            citation_segment_ids: vec![segments[0].id.clone()],
            quote_text: "决定使用桌面应用".into(),
            start_ms: Some(0),
            end_ms: Some(1),
        }],
        action_items: vec![AnalysisItemDraft {
            owner: None,
            text: "完成发布".into(),
            citation_segment_ids: vec![segments[0].id.clone()],
            quote_text: "决定使用桌面应用".into(),
            start_ms: Some(0),
            end_ms: Some(1),
        }],
        open_questions: vec![],
        custom_sections: vec![],
        chapters: vec![],
        highlights: vec![],
        quality_warning: None,
        quality_severity: None,
    };
    repository
        .save_analysis(&record.id, &version.id, "qwen", &draft)
        .unwrap();
    assert!(repository.latest_analysis(&record.id).unwrap().is_some());
    assert_eq!(
        repository.list_action_items(None, None).unwrap()[0].title,
        "完成发布"
    );
    assert_eq!(
        repository.search("完成发", None, false, 10).unwrap()[0].record_id,
        record.id
    );
    let decisions = repository.list_decisions(None, 10).unwrap();
    assert_eq!(decisions[0]["text"], "采用桌面应用");
    assert_eq!(decisions[0]["startMs"], 0);
}

#[test]
fn incomplete_latest_analysis_stays_in_pending_workflow() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "待修正分析",
            None,
            Path::new("audio/incomplete.wav"),
            "incomplete-analysis-hash",
            1,
        )
        .unwrap();
    let (version, _) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "base",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1,
                speaker_label: None,
                original_text: "这是一段测试逐字稿".into(),
            }],
        )
        .unwrap();
    let stored = repository
        .save_analysis(
            &record.id,
            &version.id,
            "qwen",
            &AnalysisDraft {
                summary: "分析结果仍需修正".into(),
                key_points: vec![],
                decisions: vec![],
                action_items: vec![],
                open_questions: vec![],
                custom_sections: vec![],
                chapters: vec![],
                highlights: vec![],
                quality_warning: Some("关键观点不足".into()),
                quality_severity: None,
            },
        )
        .unwrap();
    let refreshed = repository.get_record(&record.id).unwrap();
    assert_eq!(stored.status, "incomplete");
    assert!(!refreshed.has_analysis);
    assert_eq!(refreshed.analysis_status.as_deref(), Some("incomplete"));
}

#[test]
fn advisory_quality_warning_completes_analysis_and_stays_visible() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "建议提醒分析",
            None,
            Path::new("audio/advisory.wav"),
            "advisory-analysis-hash",
            1,
        )
        .unwrap();
    let (version, _) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "base",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1,
                speaker_label: None,
                original_text: "这是一段测试逐字稿".into(),
            }],
        )
        .unwrap();
    let stored = repository
        .save_analysis(
            &record.id,
            &version.id,
            "qwen",
            &AnalysisDraft {
                summary: "分析结果完整，但存在一条非阻断的质量提醒".into(),
                key_points: vec![],
                decisions: vec![],
                action_items: vec![],
                open_questions: vec![],
                custom_sections: vec![],
                chapters: vec![],
                highlights: vec![],
                quality_warning: Some("部分原文引述较短".into()),
                quality_severity: Some(
                    echo_memory_lib::analysis::AnalysisQualitySeverity::Advisory,
                ),
            },
        )
        .unwrap();
    let refreshed = repository.get_record(&record.id).unwrap();
    assert_eq!(stored.status, "completed");
    assert!(refreshed.has_analysis);
    assert_eq!(refreshed.analysis_status.as_deref(), Some("completed"));
    assert!(refreshed.analysis_has_quality_warning);
}

#[test]
fn project_crud_full_cycle() {
    let repo = LibraryRepository::new(database_path()).unwrap();
    let p = repo.create_project("原名").unwrap();

    let updated = repo
        .update_project(&p.id, Some("新名"), Some("archived"))
        .unwrap();
    assert_eq!(updated.name, "新名");
    assert_eq!(updated.status, "archived");

    assert_eq!(repo.get_project(&p.id).unwrap().name, "新名");

    repo.delete_project(&p.id).unwrap();
    assert!(repo.get_project(&p.id).is_err());
}

#[test]
fn empty_project_name_rejected() {
    let repo = LibraryRepository::new(database_path()).unwrap();
    assert!(repo.create_project("   ").is_err());
}

#[test]
fn record_status_transitions_and_filter() {
    let repo = LibraryRepository::new(database_path()).unwrap();
    let a = repo.create_project("A").unwrap();
    let b = repo.create_project("B").unwrap();

    let r1 = repo
        .create_record("R1", Some(&a.id), Path::new("x1"), "h1", 1000)
        .unwrap();
    repo.create_record("R2", Some(&b.id), Path::new("x2"), "h2", 2000)
        .unwrap();

    // 全部 + 按项目过滤
    assert_eq!(repo.list_records(None, false).unwrap().len(), 2);
    assert_eq!(repo.list_records(Some(&a.id), false).unwrap().len(), 1);

    // 状态推进
    let updated = repo.update_record_status(&r1.id, "transcribing").unwrap();
    assert_eq!(updated.status, "transcribing");
    // 非法状态被拒
    assert!(repo.update_record_status(&r1.id, "bogus").is_err());
}

#[test]
fn record_archive_and_restore_preserves_scope_and_hides_active_surfaces() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let project = repository.create_project("归档项目").unwrap();
    let record = repository
        .create_record(
            "归档前后保持完整",
            Some(&project.id),
            Path::new("audio/archive.wav"),
            "archive-hash",
            4_200,
        )
        .unwrap();
    let (version, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "small",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "归档记录的可检索正文".into(),
            }],
        )
        .unwrap();
    let mut draft = cited_draft(&segments[0].id, "归档记录的可检索正文");
    draft.open_questions.push(AnalysisItemDraft {
        owner: None,
        text: "恢复后是否仍需跟进".into(),
        citation_segment_ids: vec![segments[0].id.clone()],
        quote_text: "归档记录的可检索正文".into(),
        start_ms: Some(0),
        end_ms: Some(1_000),
    });
    repository
        .save_analysis(&record.id, &version.id, "qwen", &draft)
        .unwrap();
    repository
        .replace_knowledge_chunks(
            &record.id,
            &[KnowledgeChunkInput {
                id: "archive-chunk".into(),
                record_id: record.id.clone(),
                project_id: Some(project.id.clone()),
                transcript_version_id: version.id.clone(),
                segment_ids: vec![segments[0].id.clone()],
                body: "归档记录的可检索正文".into(),
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                content_hash: "archive-content".into(),
                embedding_model: "embedding-test".into(),
                embedding: vec![0.1, 0.2],
            }],
        )
        .unwrap();
    repository
        .save_knowledge_index_status(&KnowledgeIndexStatus {
            scope_key: format!("project:{}", project.id),
            status: "completed".into(),
            total_records: 1,
            processed_records: 1,
            chunk_count: 1,
            embedding_model: "embedding-test".into(),
            last_error: None,
            updated_at: "2026-01-01".into(),
        })
        .unwrap();

    let archived = repository.set_record_archived(&record.id, true).unwrap();
    assert!(archived.archived_at.is_some());
    assert!(repository.list_records(None, false).unwrap().is_empty());
    assert_eq!(
        repository
            .list_archived_records(Some(&project.id), false)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        repository.get_record(&record.id).unwrap().title,
        record.title
    );
    assert!(repository
        .find_record_by_hash("archive-hash")
        .unwrap()
        .is_some());
    assert!(repository
        .search("归档记录", Some(&project.id), false, 10)
        .unwrap()
        .is_empty());
    assert!(repository
        .list_knowledge_chunks(Some(&project.id), false, "embedding-test")
        .unwrap()
        .is_empty());
    assert_eq!(
        repository
            .knowledge_overview(Some(&project.id), false)
            .unwrap()
            .record_count,
        0
    );
    assert!(repository
        .list_action_items(Some(&project.id), None)
        .unwrap()
        .is_empty());
    assert!(repository.list_action_items_detailed().unwrap().is_empty());
    assert!(repository
        .list_decisions(Some(&project.id), 10)
        .unwrap()
        .is_empty());
    assert!(repository.list_open_questions(30).unwrap().is_empty());
    repository
        .refresh_knowledge_index_counts("embedding-test")
        .unwrap();
    let index_status = repository
        .get_knowledge_index_status(&format!("project:{}", project.id), "embedding-test")
        .unwrap();
    assert_eq!(index_status.total_records, 0);
    assert_eq!(index_status.chunk_count, 0);

    let restored = repository.set_record_archived(&record.id, false).unwrap();
    assert!(restored.archived_at.is_none());
    assert_eq!(restored.project_id, Some(project.id.clone()));
    assert_eq!(restored.title, record.title);
    assert_eq!(restored.audio_duration_ms, record.audio_duration_ms);
    assert_eq!(
        repository
            .list_records(Some(&project.id), false)
            .unwrap()
            .len(),
        1
    );
    assert!(!repository
        .search("归档记录", Some(&project.id), false, 10)
        .unwrap()
        .is_empty());
    assert_eq!(
        repository
            .knowledge_overview(Some(&project.id), false)
            .unwrap()
            .record_count,
        1
    );
    assert_eq!(
        repository
            .list_action_items(Some(&project.id), None)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(repository.list_open_questions(30).unwrap().len(), 1);

    assert!(matches!(
        repository.set_record_archived("missing-record", true),
        Err(AppError::NotFound(_))
    ));
}

#[test]
fn processing_job_lifecycle() {
    let repo = LibraryRepository::new(database_path()).unwrap();
    let p = repo.create_project("P").unwrap();
    let r = repo
        .create_record("Rec", Some(&p.id), Path::new("a"), "hh", 0)
        .unwrap();

    let job = repo.create_job(&r.id, "transcribe").unwrap();
    assert_eq!(job.status, "queued");
    assert_eq!(job.attempt_count, 0);

    // next_queued 应取到该任务
    assert_eq!(repo.next_queued_job().unwrap().unwrap().id, job.id);

    // 状态迁移不计数；真正开始一次 run 才 +1。
    let running = repo
        .update_job_status(&job.id, "transcribing", None)
        .unwrap();
    assert_eq!(running.attempt_count, 0);
    assert_eq!(repo.begin_job_run(&job.id).unwrap().attempt_count, 1);

    // 失败记录 last_error
    let failed = repo
        .update_job_status(&job.id, "failed", Some("模型超时"))
        .unwrap();
    assert_eq!(failed.status, "failed");
    assert_eq!(failed.last_error.as_deref(), Some("模型超时"));

    // 失败后队列应为空
    assert!(repo.next_queued_job().unwrap().is_none());

    assert_eq!(repo.list_jobs_for_record(&r.id).unwrap().len(), 1);

    // 非法任务类型被拒
    assert!(repo.create_job(&r.id, "bogus").is_err());
    // 记录不存在时创建任务报错
    assert!(repo.create_job("no-such-record", "analyze").is_err());
}

#[test]
fn delete_record_cascades_jobs() {
    let repo = LibraryRepository::new(database_path()).unwrap();
    let p = repo.create_project("P").unwrap();
    let r = repo
        .create_record("Rec", Some(&p.id), Path::new("a"), "cascade-h", 0)
        .unwrap();
    repo.create_job(&r.id, "transcribe").unwrap();
    repo.create_job(&r.id, "analyze").unwrap();
    assert_eq!(repo.list_jobs_for_record(&r.id).unwrap().len(), 2);

    repo.delete_record(&r.id).unwrap();
    // ON DELETE CASCADE：记录删除后其任务一并清除
    assert_eq!(repo.list_jobs_for_record(&r.id).unwrap().len(), 0);
}

#[test]
fn moving_record_updates_search_and_action_item_scope_atomically() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let source = repository.create_project("来源知识库").unwrap();
    let destination = repository.create_project("目标知识库").unwrap();
    let record = repository
        .create_record(
            "归档测试",
            Some(&source.id),
            Path::new("audio/move.wav"),
            "move-hash",
            1,
        )
        .unwrap();
    let (version, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "base",
            &[TranscriptSegmentInput {
                start_ms: 2_000,
                end_ms: 3_000,
                speaker_label: Some("未知".into()),
                original_text: "决定迁移到目标知识库".into(),
            }],
        )
        .unwrap();
    repository
        .save_analysis(
            &record.id,
            &version.id,
            "qwen",
            &AnalysisDraft {
                summary: "这是一段用于验证知识库归属同步行为的完整测试摘要。".into(),
                key_points: vec![],
                decisions: vec![],
                action_items: vec![AnalysisItemDraft {
                    owner: None,
                    text: "完成知识库迁移".into(),
                    citation_segment_ids: vec![segments[0].id.clone()],
                    quote_text: "决定迁移到目标知识库".into(),
                    start_ms: Some(2_000),
                    end_ms: Some(3_000),
                }],
                open_questions: vec![],
                custom_sections: vec![],
                chapters: vec![],
                highlights: vec![],
                quality_warning: None,
                quality_severity: None,
            },
        )
        .unwrap();

    let updated = repository
        .update_record_project(&record.id, Some(&destination.id))
        .unwrap();
    assert_eq!(updated.project_id.as_deref(), Some(destination.id.as_str()));
    assert!(repository
        .search("目标知识", Some(&source.id), false, 10)
        .unwrap()
        .is_empty());
    let result = repository
        .search("目标知识", Some(&destination.id), false, 10)
        .unwrap()
        .remove(0);
    assert_eq!(result.project_name.as_deref(), Some("目标知识库"));
    assert_eq!(result.source_type, "transcript");
    assert_eq!(result.speaker_label.as_deref(), Some("未知"));
    assert_eq!(
        result.target_segment_id.as_deref(),
        Some(segments[0].id.as_str())
    );
    assert_eq!(
        repository
            .list_action_items(Some(&destination.id), None)
            .unwrap()
            .len(),
        1
    );

    repository.update_record_project(&record.id, None).unwrap();
    assert_eq!(repository.list_records(None, true).unwrap().len(), 1);
    assert_eq!(
        repository.search("目标知识", None, true, 10).unwrap().len(),
        1
    );
}

#[test]
fn mcp_is_disabled_by_default_and_tracks_recent_calls() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    assert!(!repository.mcp_status().unwrap().enabled);
    assert!(repository.set_mcp_enabled(true).unwrap().enabled);
    repository
        .log_mcp_access("search_records", None, None)
        .unwrap();
    let status = repository.mcp_status().unwrap();
    assert_eq!(status.recent_calls[0].tool_name, "search_records");
    // 块3/F1+终审：口径文案锁三层语义（原文层只读可读 + 未确认导入排除 + 条目层仅已确认）。
    assert!(status.authorized_scope.contains("只读"));
    assert!(status.authorized_scope.contains("未确认"));
    assert!(status.authorized_scope.contains("已确认"));
}

#[test]
fn batch_move_rolls_back_when_any_record_is_missing() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let source = repository.create_project("源库").unwrap();
    let destination = repository.create_project("目标库").unwrap();
    let first = repository
        .create_record(
            "第一条",
            Some(&source.id),
            Path::new("audio/first.wav"),
            "batch-move-1",
            1,
        )
        .unwrap();
    let second = repository
        .create_record(
            "第二条",
            Some(&source.id),
            Path::new("audio/second.wav"),
            "batch-move-2",
            1,
        )
        .unwrap();

    assert!(matches!(
        repository.move_records(
            &[
                first.id.clone(),
                second.id.clone(),
                "missing-record".to_owned()
            ],
            Some(&destination.id),
        ),
        Err(AppError::NotFound(_))
    ));
    assert_eq!(
        repository.get_record(&first.id).unwrap().project_id,
        Some(source.id.clone())
    );
    assert_eq!(
        repository.get_record(&second.id).unwrap().project_id,
        Some(source.id.clone())
    );

    assert_eq!(
        repository
            .move_records(
                &[first.id.clone(), second.id.clone()],
                Some(&destination.id),
            )
            .unwrap(),
        2
    );
    assert_eq!(
        repository
            .get_record(&first.id)
            .unwrap()
            .project_id
            .as_deref(),
        Some(destination.id.as_str())
    );
    assert_eq!(
        repository
            .get_record(&second.id)
            .unwrap()
            .project_id
            .as_deref(),
        Some(destination.id.as_str())
    );
}

#[test]
fn batch_delete_rolls_back_database_and_files_when_any_record_is_missing() {
    let root = std::env::temp_dir().join(format!(
        "echo-batch-delete-rollback-{}",
        uuid::Uuid::new_v4()
    ));
    let audio_dir = root.join("audio");
    std::fs::create_dir_all(&audio_dir).unwrap();
    let first_audio = audio_dir.join("first.wav");
    std::fs::write(&first_audio, b"first").unwrap();
    let repository = LibraryRepository::new(root.join("memory.db")).unwrap();
    let first = repository
        .create_record(
            "第一条",
            None,
            Path::new("audio/first.wav"),
            "batch-delete-1",
            1,
        )
        .unwrap();

    assert!(matches!(
        repository.delete_records(&[first.id.clone(), "missing-record".to_owned()]),
        Err(AppError::NotFound(_))
    ));
    assert!(repository.get_record(&first.id).is_ok());
    assert!(first_audio.exists());

    let deleted = repository
        .delete_records(std::slice::from_ref(&first.id))
        .unwrap();
    let failures = repository.cleanup_deleted_record_files(&root, &deleted);
    assert!(failures.is_empty());
    assert!(repository.get_record(&first.id).is_err());
    assert!(!first_audio.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn batch_delete_reports_post_commit_file_cleanup_failures() {
    let root =
        std::env::temp_dir().join(format!("echo-batch-delete-files-{}", uuid::Uuid::new_v4()));
    let audio_dir = root.join("audio");
    std::fs::create_dir_all(audio_dir.join("blocked.wav")).unwrap();
    std::fs::write(audio_dir.join("ok.wav"), b"audio").unwrap();
    let repository = LibraryRepository::new(root.join("memory.db")).unwrap();
    let blocked = repository
        .create_record(
            "无法清理",
            None,
            Path::new("audio/blocked.wav"),
            "batch-delete-blocked",
            1,
        )
        .unwrap();
    let ok = repository
        .create_record(
            "可以清理",
            None,
            Path::new("audio/ok.wav"),
            "batch-delete-ok",
            1,
        )
        .unwrap();

    let deleted = repository
        .delete_records(&[blocked.id.clone(), ok.id.clone()])
        .unwrap();
    let failures = repository.cleanup_deleted_record_files(&root, &deleted);

    assert!(repository.get_record(&blocked.id).is_err());
    assert!(repository.get_record(&ok.id).is_err());
    assert!(!audio_dir.join("ok.wav").exists());
    assert_eq!(failures, vec![audio_dir.join("blocked.wav")]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn batch_delete_rejects_audio_paths_outside_library_root() {
    let parent = std::env::temp_dir().join(format!(
        "echo-batch-delete-boundary-{}",
        uuid::Uuid::new_v4()
    ));
    let root = parent.join("library");
    std::fs::create_dir_all(&root).unwrap();
    let outside_audio = parent.join("outside.wav");
    std::fs::write(&outside_audio, b"outside").unwrap();
    let repository = LibraryRepository::new(root.join("memory.db")).unwrap();
    let record = repository
        .create_record(
            "越界路径",
            None,
            Path::new("../outside.wav"),
            "batch-delete-boundary",
            1,
        )
        .unwrap();

    let deleted = repository
        .delete_records(std::slice::from_ref(&record.id))
        .unwrap();
    let failures = repository.cleanup_deleted_record_files(&root, &deleted);

    assert!(repository.get_record(&record.id).is_err());
    assert!(outside_audio.exists());
    assert_eq!(failures, vec![root.join("../outside.wav")]);
    let _ = std::fs::remove_dir_all(&parent);
}

#[test]
fn interrupted_knowledge_indexes_are_recovered_without_touching_terminal_states() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    for (scope_key, status) in [
        ("all", "indexing"),
        ("unfiled", "completed"),
        ("project:stale", "stale"),
    ] {
        repository
            .save_knowledge_index_status(&KnowledgeIndexStatus {
                scope_key: scope_key.into(),
                status: status.into(),
                total_records: 3,
                processed_records: 2,
                chunk_count: 4,
                embedding_model: "embedding-test".into(),
                last_error: None,
                updated_at: "2026-01-01T00:00:00Z".into(),
            })
            .unwrap();
    }

    assert_eq!(
        repository.recover_interrupted_knowledge_indexes().unwrap(),
        1
    );
    let recovered = repository
        .get_knowledge_index_status("all", "embedding-test")
        .unwrap();
    assert_eq!(recovered.status, "failed");
    assert!(recovered
        .last_error
        .as_deref()
        .is_some_and(|message| message.contains("应用退出而中断")));
    assert_eq!(
        repository
            .get_knowledge_index_status("unfiled", "embedding-test")
            .unwrap()
            .status,
        "completed"
    );
    assert_eq!(
        repository
            .get_knowledge_index_status("project:stale", "embedding-test")
            .unwrap()
            .status,
        "stale"
    );
    assert_eq!(
        repository.recover_interrupted_knowledge_indexes().unwrap(),
        0
    );
}

#[test]
fn interrupted_processing_jobs_recover_records_based_on_transcript_availability() {
    let repository = LibraryRepository::new(database_path()).unwrap();

    let analyzed_record = repository
        .create_record(
            "已有正文的分析任务",
            None,
            Path::new("audio/recover-analyzing.wav"),
            "recover-analyzing-hash",
            1_000,
        )
        .unwrap();
    repository
        .save_transcript(
            &analyzed_record.id,
            "whisper.cpp",
            "small",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "已经完成转写的正文".into(),
            }],
        )
        .unwrap();
    repository
        .update_record_status(&analyzed_record.id, "analyzing")
        .unwrap();
    let analyzing_job = repository
        .create_job(&analyzed_record.id, "analyze")
        .unwrap();
    repository
        .update_job_status(&analyzing_job.id, "analyzing", None)
        .unwrap();

    let transcribing_record = repository
        .create_record(
            "没有正文的转写任务",
            None,
            Path::new("audio/recover-transcribing.wav"),
            "recover-transcribing-hash",
            1_000,
        )
        .unwrap();
    repository
        .update_record_status(&transcribing_record.id, "transcribing")
        .unwrap();
    let transcribing_job = repository
        .create_job(&transcribing_record.id, "transcribe")
        .unwrap();
    repository
        .update_job_status(&transcribing_job.id, "transcribing", None)
        .unwrap();

    let completed_record = repository
        .create_record(
            "已完成任务",
            None,
            Path::new("audio/recover-completed.wav"),
            "recover-completed-hash",
            1_000,
        )
        .unwrap();
    repository
        .update_record_status(&completed_record.id, "completed")
        .unwrap();
    let completed_job = repository
        .create_job(&completed_record.id, "transcribe")
        .unwrap();
    repository
        .update_job_status(&completed_job.id, "completed", None)
        .unwrap();

    assert_eq!(repository.recover_interrupted_processing_jobs().unwrap(), 2);
    assert_eq!(
        repository.get_record(&analyzed_record.id).unwrap().status,
        "completed"
    );
    assert_eq!(
        repository
            .get_record(&transcribing_record.id)
            .unwrap()
            .status,
        "failed"
    );
    for job_id in [&analyzing_job.id, &transcribing_job.id] {
        let job = repository.get_job(job_id).unwrap();
        assert_eq!(job.status, "failed");
        assert!(job
            .last_error
            .as_deref()
            .is_some_and(|message| message.contains("应用退出而中断")));
    }
    assert_eq!(
        repository.get_record(&completed_record.id).unwrap().status,
        "completed"
    );
    assert_eq!(
        repository.get_job(&completed_job.id).unwrap().status,
        "completed"
    );
    assert_eq!(repository.recover_interrupted_processing_jobs().unwrap(), 0);
}

#[test]
fn search_handles_natural_language_ascii_and_symbol_only_queries() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "Knowledge planning meeting",
            None,
            Path::new("audio/search-boundary.wav"),
            "search-boundary-hash",
            1_000,
        )
        .unwrap();
    repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "small",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "团队确认采用本地知识库方案，并完成 launch checklist。".into(),
            }],
        )
        .unwrap();

    assert_eq!(
        repository
            .search("我们什么时候确认采用本地知识库方案", None, false, 10)
            .unwrap()[0]
            .record_id,
        record.id
    );
    assert_eq!(
        repository
            .search("launch checklist", None, false, 10)
            .unwrap()[0]
            .record_id,
        record.id
    );
    assert!(repository
        .search("!!!???", None, false, 10)
        .unwrap()
        .is_empty());
}

#[test]
fn interrupted_memory_snapshots_are_recovered_on_startup() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let scope = MemoryScope {
        kind: "all".to_owned(),
        project_id: None,
    };
    let interrupted = repository
        .create_memory_snapshot(
            &MemoryViewKind::Map,
            &scope,
            (None, None),
            "test-model",
            &[],
            "interrupted-hash",
        )
        .unwrap();
    let completed = repository
        .create_memory_snapshot(
            &MemoryViewKind::Evolution,
            &scope,
            (None, None),
            "test-model",
            &[],
            "completed-hash",
        )
        .unwrap();
    repository
        .finish_memory_snapshot(
            &completed.id,
            MemoryGenerationStatus::Completed,
            &MemorySnapshotResult::default(),
            None,
            None,
        )
        .unwrap();

    assert_eq!(
        repository.recover_interrupted_memory_snapshots().unwrap(),
        1
    );
    let recovered = repository.get_memory_snapshot(&interrupted.id).unwrap();
    assert_eq!(recovered.status, MemoryGenerationStatus::Failed);
    assert!(recovered
        .error_message
        .as_deref()
        .is_some_and(|message| message.contains("应用退出而中断")));
    assert_eq!(
        repository
            .get_memory_snapshot(&completed.id)
            .unwrap()
            .status,
        MemoryGenerationStatus::Completed
    );
    assert_eq!(
        repository.recover_interrupted_memory_snapshots().unwrap(),
        0
    );
}

#[test]
fn memory_snapshots_are_versioned_keep_feedback_and_become_stale() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "记忆来源",
            None,
            Path::new("audio/memory.wav"),
            "memory-snapshot-hash",
            1_000,
        )
        .unwrap();
    let scope = MemoryScope {
        kind: "all".to_owned(),
        project_id: None,
    };
    let source_ids = vec![record.id.clone()];
    let first = repository
        .create_memory_snapshot(
            &MemoryViewKind::Evolution,
            &scope,
            (None, None),
            "test-model",
            &source_ids,
            "hash-v1",
        )
        .unwrap();
    let mut first_result = MemorySnapshotResult::default();
    first_result.evolution_items.push(EvolutionItem {
        id: "evolution-1".to_owned(),
        topic: "测试主题".to_owned(),
        change_type: "changed".to_owned(),
        before_text: "之前".to_owned(),
        after_text: "之后".to_owned(),
        reason: "测试".to_owned(),
        occurred_at: "2026-01-01T00:00:00Z".to_owned(),
        inferred: false,
        confidence: None,
        sources: vec![],
    });
    repository
        .finish_memory_snapshot(
            &first.id,
            MemoryGenerationStatus::Completed,
            &first_result,
            None,
            None,
        )
        .unwrap();
    let feedback = repository
        .update_memory_feedback(&first.id, "evolution-1", "confirmed", "保留这个判断")
        .unwrap();
    assert_eq!(feedback.decision, "confirmed");
    assert_eq!(repository.list_memory_feedback(&first.id).unwrap().len(), 1);
    assert!(repository
        .update_memory_feedback(&first.id, "missing-item", "rejected", "不应保存")
        .is_err());
    assert_eq!(repository.list_memory_feedback(&first.id).unwrap().len(), 1);

    let second = repository
        .create_memory_snapshot(
            &MemoryViewKind::Evolution,
            &scope,
            (None, None),
            "test-model",
            &source_ids,
            "hash-v2",
        )
        .unwrap();
    let mut second_result = MemorySnapshotResult::default();
    second_result.evolution_items.push(EvolutionItem {
        id: "evolution-2".to_owned(),
        topic: "另一个测试主题".to_owned(),
        change_type: "changed".to_owned(),
        before_text: "之前".to_owned(),
        after_text: "之后".to_owned(),
        reason: "测试".to_owned(),
        occurred_at: "2026-01-02T00:00:00Z".to_owned(),
        inferred: false,
        confidence: None,
        sources: vec![],
    });
    repository
        .finish_memory_snapshot(
            &second.id,
            MemoryGenerationStatus::Completed,
            &second_result,
            None,
            None,
        )
        .unwrap();
    assert!(repository
        .update_memory_feedback(&first.id, "evolution-2", "confirmed", "跨快照条目")
        .is_err());
    assert_eq!(repository.list_memory_feedback(&first.id).unwrap().len(), 1);
    let versions = repository
        .list_memory_snapshots(&MemoryViewKind::Evolution, &scope, None, None)
        .unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].id, second.id);
    assert_eq!(versions[0].version, 2);
    assert_eq!(versions[1].id, first.id);
    assert_eq!(versions[1].version, 1);

    repository
        .update_record_title(&record.id, "记忆来源（已编辑）")
        .unwrap();
    assert!(repository.get_memory_snapshot(&first.id).unwrap().is_stale);
    assert!(repository.get_memory_snapshot(&second.id).unwrap().is_stale);
    assert_eq!(
        repository
            .feedback_context(&MemoryViewKind::Evolution, &scope)
            .unwrap()[0]
            .note,
        "保留这个判断"
    );
}

/* ------------------------------ v0.3.0：收件箱 / 词汇库 / 仪表盘 ------------------------------ */

#[test]
fn inbox_watch_folders_and_seen_files_track_lifecycle() {
    let path = database_path();
    let repository = LibraryRepository::new(path.clone()).unwrap();

    let folder = repository
        .add_watch_folder("/tmp/echo-inbox-test", "测试监听")
        .unwrap();
    assert!(repository.list_watch_folders().unwrap().len() == 1);
    assert!(repository
        .seen_file_by_path("/tmp/nope.m4a")
        .unwrap()
        .is_none());

    let now = chrono::Utc::now().to_rfc3339();
    let seen = echo_memory_lib::types::InboxSeenFile {
        id: uuid::Uuid::new_v4().to_string(),
        source_kind: "folder".to_owned(),
        source_path: folder.path.clone(),
        file_path: "/tmp/echo-inbox-test/meeting.m4a".to_owned(),
        file_name: "meeting.m4a".to_owned(),
        file_size: 1024,
        mtime_ms: 1_700_000_000_000,
        sha256: None,
        status: "pending".to_owned(),
        record_id: None,
        error_message: None,
        seen_at: now.clone(),
        updated_at: now,
    };
    repository.insert_seen_file(&seen).unwrap();
    assert_eq!(
        repository
            .seen_file_by_path("/tmp/echo-inbox-test/meeting.m4a")
            .unwrap()
            .unwrap()
            .status,
        "pending"
    );
    repository
        .update_seen_file_status(&seen.id, "imported", Some("record-1"), None)
        .unwrap();
    let counts = repository.inbox_status_counts().unwrap();
    assert_eq!(counts.imported, 1);
    assert_eq!(counts.pending, 0);
    assert_eq!(repository.recent_seen_files(5).unwrap().len(), 1);

    repository.remove_watch_folder(&folder.id).unwrap();
    assert!(repository.list_watch_folders().unwrap().is_empty());
    let _ = std::fs::remove_file(path);
}

#[test]
fn hotwords_prompt_is_bounded_and_deduplicated() {
    let path = database_path();
    let repository = LibraryRepository::new(path.clone()).unwrap();

    repository.add_hotword("回声记忆", "").unwrap();
    repository.add_hotword("小能熊", "笔记里出现").unwrap();
    // 同词重复添加走 upsert，不产生两行。
    repository.add_hotword("小能熊", "更新备注").unwrap();
    let hotwords = repository.list_hotwords().unwrap();
    assert_eq!(hotwords.len(), 2);
    let prompt = repository.hotwords_prompt().unwrap();
    assert!(prompt.starts_with("术语表："));
    assert!(prompt.contains("回声记忆") && prompt.contains("小能熊"));
    assert!(prompt.chars().count() <= 162);

    let overflow = repository.add_hotword(&"词".repeat(41), "").unwrap_err();
    assert!(overflow.to_string().contains("热词无效"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn onboarding_and_settings_round_trip() {
    let path = database_path();
    let repository = LibraryRepository::new(path.clone()).unwrap();

    assert!(repository.onboarding_completed_at().unwrap().is_none());
    assert!(!repository.inbox_usb_detection().unwrap());
    repository.set_inbox_usb_detection(true).unwrap();
    repository.complete_onboarding().unwrap();
    assert!(repository.onboarding_completed_at().unwrap().is_some());
    assert!(repository.inbox_usb_detection().unwrap());
    repository.reset_onboarding().unwrap();
    assert!(repository.onboarding_completed_at().unwrap().is_none());
    let _ = std::fs::remove_file(path);
}

#[test]
fn dock_chat_roundtrip_keeps_history_and_clears() {
    let path = database_path();
    let repository = LibraryRepository::new(path.clone()).unwrap();

    assert!(repository.latest_dock_chat().unwrap().is_none());
    let chat = repository.create_dock_chat("local", "新对话").unwrap();
    let first = repository
        .append_dock_message(&chat.id, "user", "帮我总结这条录音", "summary")
        .unwrap();
    let second = repository
        .append_dock_message(&chat.id, "assistant", "核心结论是……", "summary")
        .unwrap();
    repository
        .touch_dock_chat(&chat.id, Some("帮我总结这条录音"))
        .unwrap();

    let latest = repository.latest_dock_chat().unwrap().unwrap();
    assert_eq!(latest.id, chat.id);
    assert_eq!(latest.title, "帮我总结这条录音");
    let history = repository.list_dock_messages(&chat.id, 10).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].id, first.id);
    assert_eq!(history[1].id, second.id);
    // 限制条数时保留最新的消息。
    let limited = repository.list_dock_messages(&chat.id, 1).unwrap();
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].id, second.id);

    repository.clear_dock_chats().unwrap();
    assert!(repository.latest_dock_chat().unwrap().is_none());
    let _ = std::fs::remove_file(path);
}

#[test]
fn deleting_a_record_cascades_to_transcripts_and_analyses() {
    // 删记录必须把转写、分析、待办一起带走——否则知识索引和搜索里留一堆孤儿数据。
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "待删除",
            None,
            Path::new("audio/delete.wav"),
            "delete-hash",
            1_000,
        )
        .unwrap();
    let (version, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "small",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "确认采用本地知识库".into(),
            }],
        )
        .unwrap();
    repository
        .save_analysis(
            &record.id,
            &version.id,
            "qwen",
            &cited_draft(&segments[0].id, "确认采用本地知识库"),
        )
        .unwrap();

    repository.delete_record(&record.id).unwrap();

    assert!(repository.get_record(&record.id).is_err());
    assert!(repository
        .list_transcript_segments(&record.id)
        .unwrap()
        .is_empty());
    assert!(repository.latest_analysis(&record.id).unwrap().is_none());
    assert!(repository.list_action_items(None, None).unwrap().is_empty());
    // 再删一次要报「不存在」，命令层据此区分「已经没了」和真失败。
    assert!(matches!(
        repository.delete_record(&record.id),
        Err(AppError::NotFound(_))
    ));
}

#[test]
fn removing_record_files_takes_audio_and_preprocessed_dir() {
    // 删除要把磁盘上的原始音频和 raw/<记录>/ 下的预处理产物一起清掉，
    // 否则资料库目录里会无限堆积没人引用的文件。
    let root = std::env::temp_dir().join(format!("echo-delete-files-{}", uuid::Uuid::new_v4()));
    let audio_dir = root.join("audio").join("2026").join("09");
    std::fs::create_dir_all(&audio_dir).unwrap();
    std::fs::create_dir_all(root.join("raw").join("rec-1")).unwrap();
    let audio = audio_dir.join("rec-1.m4a");
    std::fs::write(&audio, b"fake audio").unwrap();
    std::fs::write(
        root.join("raw").join("rec-1").join("job-enhanced.wav"),
        b"fake wav",
    )
    .unwrap();

    let repository = LibraryRepository::new(root.join("memory.db")).unwrap();
    repository
        .create_record(
            "录音",
            None,
            Path::new("audio/2026/09/rec-1.m4a"),
            "files-hash",
            1_000,
        )
        .unwrap();
    let record_id = repository.list_records(None, false).unwrap()[0].id.clone();

    let failed = repository.remove_record_files(&root, &record_id);

    assert!(failed.is_empty(), "清理失败的文件: {failed:?}");
    assert!(!audio.exists(), "原始音频应已删除");
    assert!(
        !root.join("raw").join(&record_id).exists(),
        "预处理目录应已删除"
    );
    // 文件本来就不存在时不算失败。
    assert!(repository.remove_record_files(&root, &record_id).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn moving_a_record_between_knowledge_bases_updates_scope() {
    // 批量移动的基础能力：单条记录的归属可在知识库之间切换，也能移回未归档。
    let repository = LibraryRepository::new(database_path()).unwrap();
    let first = repository.create_project("Alpha").unwrap();
    let second = repository.create_project("Beta").unwrap();
    let record = repository
        .create_record(
            "访谈",
            None,
            Path::new("audio/move.wav"),
            "move-hash",
            1_000,
        )
        .unwrap();
    assert_eq!(record.project_id, None);

    let moved = repository
        .update_record_project(&record.id, Some(&first.id))
        .unwrap();
    assert_eq!(moved.project_id.as_deref(), Some(first.id.as_str()));
    assert_eq!(moved.project_name.as_deref(), Some("Alpha"));

    let moved = repository
        .update_record_project(&record.id, Some(&second.id))
        .unwrap();
    assert_eq!(moved.project_name.as_deref(), Some("Beta"));

    let unfiled = repository.update_record_project(&record.id, None).unwrap();
    assert_eq!(unfiled.project_id, None);
    assert_eq!(unfiled.project_name, None);

    // 目标知识库不存在时必须报错，不能把记录挂到野项目上。
    assert!(repository
        .update_record_project(&record.id, Some("no-such-project"))
        .is_err());
}

#[test]
fn memory_feedback_batch_writes_atomically_and_validates_entries() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "批量反馈来源",
            None,
            Path::new("audio/batch.wav"),
            "memory-batch-hash",
            1_000,
        )
        .unwrap();
    let scope = MemoryScope {
        kind: "all".to_owned(),
        project_id: None,
    };
    let snapshot = repository
        .create_memory_snapshot(
            &MemoryViewKind::Evolution,
            &scope,
            (None, None),
            "test-model",
            std::slice::from_ref(&record.id),
            "hash-batch",
        )
        .unwrap();
    let mut result = MemorySnapshotResult::default();
    for id in ["evolution-1", "evolution-2", "evolution-3"] {
        result.evolution_items.push(EvolutionItem {
            id: id.to_owned(),
            topic: "批量主题".to_owned(),
            change_type: "added".to_owned(),
            before_text: String::new(),
            after_text: "之后".to_owned(),
            reason: "测试".to_owned(),
            occurred_at: "2026-01-01T00:00:00Z".to_owned(),
            inferred: true,
            confidence: None,
            sources: vec![],
        });
    }
    repository
        .finish_memory_snapshot(
            &snapshot.id,
            MemoryGenerationStatus::Completed,
            &result,
            None,
            None,
        )
        .unwrap();

    // 正常批量：三条一次写入
    let saved = repository
        .update_memory_feedback_batch(
            &snapshot.id,
            &[
                (
                    "evolution-1".to_owned(),
                    "confirmed".to_owned(),
                    String::new(),
                ),
                (
                    "evolution-2".to_owned(),
                    "confirmed".to_owned(),
                    String::new(),
                ),
                (
                    "evolution-3".to_owned(),
                    "rejected".to_owned(),
                    "证据不足".to_owned(),
                ),
            ],
        )
        .unwrap();
    assert_eq!(saved.len(), 3);
    assert_eq!(
        repository.list_memory_feedback(&snapshot.id).unwrap().len(),
        3
    );

    // 混入不存在的条目：整体回滚，之前写入的一条都不能落库
    let before = repository.list_memory_feedback(&snapshot.id).unwrap().len();
    assert!(repository
        .update_memory_feedback_batch(
            &snapshot.id,
            &[
                (
                    "evolution-1".to_owned(),
                    "rejected".to_owned(),
                    "改主意".to_owned()
                ),
                (
                    "missing-item".to_owned(),
                    "confirmed".to_owned(),
                    String::new()
                ),
            ],
        )
        .is_err());
    let after = repository.list_memory_feedback(&snapshot.id).unwrap();
    assert_eq!(after.len(), before);
    // 回滚验证：evolution-1 的决策没有被改成 rejected
    assert_eq!(
        after
            .iter()
            .find(|entry| entry.item_id == "evolution-1")
            .unwrap()
            .decision,
        "confirmed"
    );

    // 非法 decision 在校验阶段就要拒绝，不进入写库路径
    assert!(repository
        .update_memory_feedback_batch(
            &snapshot.id,
            &[("evolution-1".to_owned(), "maybe".to_owned(), String::new())],
        )
        .is_err());
    assert_eq!(
        repository.list_memory_feedback(&snapshot.id).unwrap().len(),
        before
    );

    // 空批次是合法调用，不报错也不写库
    assert!(repository
        .update_memory_feedback_batch(&snapshot.id, &[])
        .unwrap()
        .is_empty());
}

/// 启动恢复候选：只有「应用退出中断」文案的转写任务入选。
/// attempt_count 不再作为恢复预算，长录音不会因为状态迁移次数被永久排除。
#[test]
fn interrupted_transcriptions_ignore_legacy_attempt_count() {
    use echo_memory_lib::db::repository::INTERRUPTED_JOB_ERROR;
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "中断恢复",
            None,
            Path::new("audio/interrupted.wav"),
            "interrupted-hash",
            1_000,
        )
        .unwrap();
    let job = repository.create_job(&record.id, "transcribe").unwrap();
    // 普通失败不属于恢复候选。
    repository
        .update_job_status(&job.id, "failed", Some("Ollama 未返回内容"))
        .unwrap();
    assert!(repository.interrupted_transcriptions().unwrap().is_empty());

    repository
        .update_job_status(&job.id, "failed", Some(INTERRUPTED_JOB_ERROR))
        .unwrap();
    let candidates = repository.interrupted_transcriptions().unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].0, record.id);
    assert_eq!(candidates[0].1, job.id);

    // 即使 legacy attempt_count 很高，中断任务仍可恢复；块级重试预算另行控制。
    for _ in 0..6 {
        repository.begin_job_run(&job.id).unwrap();
    }
    repository
        .update_job_status(&job.id, "failed", Some(INTERRUPTED_JOB_ERROR))
        .unwrap();
    assert_eq!(repository.interrupted_transcriptions().unwrap().len(), 1);
}

/// 单条记录「补充信息」随分析版本落库并在 latest_analysis 完整回读；
/// 未填写时是空串（迁移默认值），而不是 NULL。
#[test]
fn analysis_instruction_round_trips_and_defaults_to_empty() {
    let repository = LibraryRepository::new(database_path()).unwrap();
    let record = repository
        .create_record(
            "补充要求回读",
            None,
            Path::new("audio/instruction.wav"),
            "instruction-hash",
            1_000,
        )
        .unwrap();
    let (version, segments) = repository
        .save_transcript(
            &record.id,
            "whisper.cpp",
            "small",
            &[TranscriptSegmentInput {
                start_ms: 0,
                end_ms: 1_000,
                speaker_label: None,
                original_text: "确认采用本地知识库".into(),
            }],
        )
        .unwrap();

    let template = repository
        .get_analysis_template("builtin-standard")
        .unwrap();
    repository
        .save_analysis_with_provider_and_template(
            &record.id,
            &version.id,
            "ollama",
            "qwen",
            &cited_draft(&segments[0].id, "确认采用本地知识库"),
            &template,
            "只保留待办事项，按负责人分组",
        )
        .unwrap();
    let stored = repository.latest_analysis(&record.id).unwrap().unwrap();
    assert_eq!(stored.analysis_instruction, "只保留待办事项，按负责人分组");

    // 走不带指令的保存路径时为空串，前端回显为「未填写」。
    repository
        .save_analysis(
            &record.id,
            &version.id,
            "qwen",
            &cited_draft(&segments[0].id, "确认采用本地知识库"),
        )
        .unwrap();
    let stored = repository.latest_analysis(&record.id).unwrap().unwrap();
    assert_eq!(stored.analysis_instruction, "");
}
