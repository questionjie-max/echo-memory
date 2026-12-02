import { describe, expect, it } from "vitest";
import type { RecordBrief } from "../../src/shared/types";
import { recordStatusLabel, recordStatusTone } from "../../src/lib/record-status";

function record(overrides: Partial<RecordBrief> = {}): RecordBrief {
  return {
    id: "r1",
    title: "测试录音",
    projectId: null,
    projectName: null,
    sourceType: "recording",
    audioHash: "hash",
    audioDurationMs: 60_000,
    importedAt: "2026-11-25T00:00:00Z",
    status: "completed",
    hasTranscript: true,
    hasAnalysis: true,
    analysisStatus: "completed",
    analysisHasQualityWarning: false,
    lastAnalysisError: null,
    analysisTemplateId: null,
    processingStage: null,
    progressCurrent: 0,
    progressTotal: 0,
    archivedAt: null,
    importConfirmedAt: null,
    ...overrides,
  };
}

describe("record status separation", () => {
  it("does not call an analysis failure a transcription failure", () => {
    const value = record({
      status: "failed",
      latestTranscriptionStatus: "completed",
      latestAnalysisJobStatus: "failed",
      lastAnalysisError: "分析 JSON 无效",
    });
    expect(recordStatusLabel(value)).toBe("分析失败");
    expect(recordStatusTone(value)).toBe("error");
  });

  it("surfaces a failed re-transcription even when an older transcript exists", () => {
    const value = record({
      latestTranscriptionStatus: "failed",
      lastTranscriptionError: "模型加载失败",
    });
    expect(recordStatusLabel(value)).toBe("重新转写失败");
    expect(recordStatusTone(value)).toBe("error");
  });

  it("distinguishes no speech from a failed transcription", () => {
    const value = record({
      hasTranscript: false,
      latestTranscriptionStatus: "completed",
      latestTranscriptionOutcome: "no_speech",
    });
    expect(recordStatusLabel(value)).toBe("未检测到人声");
    expect(recordStatusTone(value)).toBe("attention");
  });

  it("clears the analysis error after a successful retry", () => {
    const value = record({
      latestAnalysisJobStatus: "completed",
      lastAnalysisError: null,
    });
    expect(recordStatusLabel(value)).toBe("待归档");
    expect(recordStatusTone(value)).toBe("done");
  });
});
