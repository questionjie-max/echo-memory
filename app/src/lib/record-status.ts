import type { RecordBrief } from "../shared/types";
import { isProcessingStatus } from "./format";

export type RecordStatusTone = "error" | "progress" | "attention" | "done";

const PROCESSING_LABELS = {
  queued: "等待转写",
  preparing: "准备中",
  transcribing: "转写中",
  analyzing: "分析中",
  waiting_retry: "等待自动重试",
  cancelling: "正在暂停",
  paused: "已暂停",
  cancelled: "已取消",
  completed: "已处理",
  failed: "处理失败",
} as const;

/** 统一的记录状态文案：转写与分析不再共用一个 failed 语义。 */
export function recordStatusLabel(record: RecordBrief): string {
  const transcription = record.latestTranscriptionStatus;
  const analysisJob = record.latestAnalysisJobStatus;

  if (isProcessingStatus(record.status)) {
    if (record.activeJobType === "analyze" || record.status === "analyzing") return "分析中";
    return PROCESSING_LABELS[record.status];
  }

  if (transcription === "failed") {
    return record.hasTranscript ? "重新转写失败" : "转写失败";
  }
  if (!record.hasTranscript && record.latestTranscriptionOutcome === "no_speech") {
    return "未检测到人声";
  }
  if (analysisJob === "failed" || (!record.hasAnalysis && record.lastAnalysisError)) {
    return "分析失败";
  }
  if (record.status === "failed") {
    return record.hasTranscript ? "处理失败" : "转写失败";
  }
  if (record.analysisStatus === "stale") return "分析需要更新";
  if (record.analysisStatus === "incomplete") return "分析不完整";
  if (record.analysisStatus === "completed" && record.analysisHasQualityWarning) {
    return "已完成 · 有质量提醒";
  }
  if (!record.hasAnalysis) return "待分析";
  if (!record.projectId) return "待归档";
  return "已完成";
}

export function recordStatusTone(record: RecordBrief): RecordStatusTone {
  if (record.latestTranscriptionStatus === "failed") return "error";
  if (!record.hasTranscript && record.latestTranscriptionOutcome === "no_speech") return "attention";
  if (record.latestAnalysisJobStatus === "failed" || (!record.hasAnalysis && record.lastAnalysisError)) {
    return "error";
  }
  if (record.status === "failed") return "error";
  if (isProcessingStatus(record.status)) return "progress";
  if (record.status === "paused" || record.status === "cancelled") return "attention";
  if (record.analysisStatus === "completed" && record.analysisHasQualityWarning) return "attention";
  if (record.analysisStatus === "stale" || record.analysisStatus === "incomplete") return "attention";
  return "done";
}
