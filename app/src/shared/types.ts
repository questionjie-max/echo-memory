/**
 * 跨边界共享类型（前端 ↔ Rust 后端）
 * -------------------------------------------------------------
 * 这些接口与 src-tauri/src/types.rs 中的结构体一一对应，
 * 经由 Tauri 的 serde_json 序列化约定保持字段名一致。
 *
 * 统一约定（与「架构与数据.md」对齐）：
 *   - 所有 ID 为 UUID 字符串；
 *   - 所有时间为 UTC ISO-8601 字符串；
 *   - 音频位置统一用毫秒整数（number）。
 *
 * 前端是这些类型的唯一消费方与契约参照；后端结构体
 * 须通过 #[serde(rename_all = "camelCase")] 保持字段名一致。
 */

/* ---------------- 领域模型（M1 起落地数据库，此处仅定义契约） ---------------- */

export type RecordStatus =
  | "queued"
  | "preparing"
  | "transcribing"
  | "analyzing"
  | "waiting_retry"
  | "paused"
  | "cancelling"
  | "cancelled"
  | "completed"
  | "failed";

export type JobType = "transcribe" | "analyze";

export type RecordingStatus =
  | "idle"
  | "starting"
  | "recording"
  | "paused"
  | "finalizing"
  | "completed"
  | "failed";

export type MicrophonePermission =
  | "undetermined"
  | "denied"
  | "granted"
  | "unsupported";

export interface RecordingState {
  status: RecordingStatus;
  sessionId: string | null;
  elapsedMs: number;
  inputLevelDb: number | null;
  peakLevelDb: number | null;
  filePath: string | null;
  error: string | null;
}

export interface StoppedRecording {
  sessionId: string;
  recordId: string;
  durationMs: number;
  title: string;
}

export interface RecoverableRecording {
  sessionId: string;
  status: string;
  title: string;
  startedAt: string;
  durationMs: number;
  writtenBytes: number;
  lastError: string | null;
  /** 会话来源：microphone（麦克风）或 system（系统内放声）。 */
  source: string;
}

/** 系统内放声采集权限状态（macOS 15 的「屏幕与系统声音录制」）。 */
export type SystemAudioPermission =
  | "undetermined"
  | "denied"
  | "granted"
  | "unsupported";

/** 录音来源：麦克风、系统内放声、双路（麦克风+系统声合并为立体声）。 */
export type CaptureSource = "microphone" | "system" | "both";

/** 可供选择的麦克风输入设备；id 为空字符串时表示系统默认设备。 */
export interface RecordingInputDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

/** 当前可被系统内录按应用过滤的运行中应用。 */
export interface SystemAudioApplication {
  bundleId: string;
  name: string;
  processId: number;
}

/** 实时文字的一句（会话绝对时间轴，毫秒）。 */
export interface LiveSegment {
  startMs: number;
  endMs: number;
  text: string;
}

/** 实时文字每拍推送：newFinal 新定稿（含被接续合并改写后重发的尾句），provisionalTail 压线句。 */
export interface LiveTickPayload {
  sessionId: string;
  source: string;
  newFinal: LiveSegment[];
  provisionalTail: LiveSegment[];
  committedMs: number;
  capturedMs: number;
  sentAtUnixMs: number;
}

/** 实时文字可用性状态（模型不可用等）。 */
export interface LiveStatusPayload {
  sessionId: string;
  source: string;
  available: boolean;
  message: string;
}

/* ---------- 会议纪要（v1.1 块3/块4） ---------- */

export type MinutesStatus = "pending" | "generating" | "completed" | "failed";

export type MinutesItemStatus = "provisional" | "confirmed";

export interface MinutesEvidence {
  startMs: number;
  endMs: number;
  quoteText: string;
}

export interface MinutesItem {
  id: string;
  kind: "conclusion" | "action";
  text: string;
  owner: string | null;
  evidence: MinutesEvidence;
}

export interface MinutesTopic {
  id: string;
  title: string;
  summary: string;
  startMs: number | null;
  endMs: number | null;
}

export interface GlossaryEntry {
  term: string;
  variants: string[];
}

export interface MinutesDocument {
  topics: MinutesTopic[];
  conclusions: MinutesItem[];
  actionItems: MinutesItem[];
  glossary: GlossaryEntry[];
  droppedUnverifiable: number;
}

export interface MinutesView {
  recordId: string;
  status: MinutesStatus;
  document: MinutesDocument | null;
  itemStatuses: [string, MinutesItemStatus][];
  provider: string | null;
  model: string | null;
  error: string | null;
  generatedAt: string | null;
}

/** 实时增量纪要事件（块5）：document 为完整覆盖，前端整体替换。 */
export interface LiveMinutesEventPayload {
  sessionId: string;
  source: string;
  document: MinutesDocument;
  /** 本轮因无法溯源被丢弃的条目数（fail-closed 透明度）。 */
  droppedUnverifiable: number;
  generatedAtUnixMs: number;
  runIndex: number;
}

export interface Project {
  id: string; // UUID
  name: string;
  status: "active" | "archived";
  createdAt: string; // UTC ISO-8601
  updatedAt: string; // UTC ISO-8601
}

export interface RecordBrief {
  id: string; // UUID
  title: string;
  projectId: string | null; // UUID
  projectName: string | null;
  /** import/recording 表示音频，document 表示导入的文字文档 */
  sourceType: string;
  audioHash: string; // SHA-256
  audioDurationMs: number; // 毫秒整数
  importedAt: string; // UTC ISO-8601
  status: RecordStatus;
  hasTranscript: boolean;
  hasAnalysis: boolean;
  analysisStatus: "completed" | "incomplete" | "stale" | null;
  analysisHasQualityWarning: boolean;
  lastAnalysisError: string | null;
  analysisTemplateId: string | null;
  processingStage: string | null;
  progressCurrent: number;
  progressTotal: number;
  archivedAt: string | null;
  /** 块4 导入确认门：document/chat 的确认时间；null=未确认（对 MCP 不可见）。录音类无此语义（null 但不显示未确认）。 */
  importConfirmedAt: string | null;
  /** 最近一次转写任务状态；与 records.processing_status 的分析阶段分开。 */
  latestTranscriptionStatus?: string | null;
  /** 最近一次转写任务错误；重新转写失败时不会被旧逐字稿掩盖。 */
  lastTranscriptionError?: string | null;
  /** 最近一次分析任务状态，用于区分“分析失败”和“转写失败”。 */
  latestAnalysisJobStatus?: string | null;
  latestTranscriptionOutcome?: string | null;
  /** 当前活跃任务（转写或分析），供轻量状态轮询使用。 */
  activeJobId?: string | null;
  activeJobType?: "transcribe" | "analyze" | null;
}

export interface TranscriptSegment {
  id: string; // UUID
  recordId: string; // UUID
  sequence: number;
  speakerLabel: string | null;
  startMs: number; // 毫秒整数
  endMs: number; // 毫秒整数
  originalText: string;
  normalizedText: string | null;
  normalizationVersion: string | null;
  editedText: string | null;
}

export interface TranscriptionPreview {
  segments: Pick<TranscriptSegment, "startMs" | "endMs" | "originalText">[];
  completedChunks: number;
  totalChunks: number;
  outcome: string | null;
}

export interface TranscriptBlock {
  id: string;
  segmentIds: string[];
  startMs: number;
  endMs: number;
  text: string;
  speakerLabel: string | null;
  segments: TranscriptSegment[];
}

export interface TranscriptVersion {
  id: string;
  recordId: string;
  provider: string;
  model: string;
  status: string;
  language: string;
  pipelineVersion: string;
  preprocessingJson: string;
  createdAt: string;
}

export interface AudioPreprocessorStatus {
  enhancedAvailable: boolean;
  engine: string;
  executablePath: string | null;
  version: string | null;
}

export interface SearchResult {
  recordId: string;
  projectId: string | null;
  projectName: string | null;
  sourceId: string;
  targetSegmentId: string | null;
  sourceType: "title" | "transcript" | "analysis";
  title: string;
  snippet: string;
  importedAt: string;
  speakerLabel: string | null;
  startMs: number | null;
  endMs: number | null;
}

export interface AnalysisResultItem {
  text: string;
  citation_segment_ids?: string[];
  quote_text?: string;
  start_ms?: number;
  end_ms?: number;
}

/** 长内容的章节导航：start_ms 由首个引用片段推导，可点击跳播。 */
export interface AnalysisChapter {
  title: string;
  summary?: string;
  citation_segment_ids?: string[];
  start_ms?: number;
  end_ms?: number;
}

/** 逐字金句：quote_text 已通过后端逐字校验。 */
export interface AnalysisHighlight {
  quote_text?: string;
  citation_segment_ids?: string[];
  start_ms?: number;
  end_ms?: number;
}

export interface AnalysisContent {
  summary: string;
  key_points?: AnalysisResultItem[];
  decisions?: AnalysisResultItem[];
  action_items?: AnalysisResultItem[];
  open_questions?: AnalysisResultItem[];
  quality_warning?: string;
  custom_sections?: AnalysisCustomSection[];
  /** v0.9：章节与金句；老分析没有这两个字段。 */
  chapters?: AnalysisChapter[];
  highlights?: AnalysisHighlight[];
}

export interface TemplateSection {
  key: string;
  title: string;
  format: "paragraph" | "list";
  instruction: string;
}

export interface AnalysisCustomSection {
  key: string;
  title: string;
  format: "paragraph" | "list";
  text?: string;
  items?: AnalysisResultItem[];
}

export interface AnalysisTemplate {
  id: string;
  name: string;
  description: string;
  focusInstructions: string;
  customSections: TemplateSection[];
  isBuiltin: boolean;
  createdAt: string;
  updatedAt: string;
}

export type MinutesMode = "follow" | "local" | "external";

export interface KnowledgeSettings {
  transcriptionLanguage: string;
  whisperModelPath: string;
  analysisModel: string;
  embeddingModel: string;
  /** 纪要来源：跟随分析 / 本机指定模型 / 第三方指定模型。 */
  minutesMode: MinutesMode;
  /** 本机纪要模型；空表示跟随分析。 */
  minutesModel: string;
  /** 第三方纪要模型；空表示跟随分析；账号复用分析槽位。 */
  minutesExternalModel: string;
}

export interface LocalModelInfo { name: string; size: number; }
export interface LocalWhisperModel { id: string; path: string; size: number; }

/** 应用内可下载的推荐模型。尺寸由后端给，前端不再自己硬编码一份。 */
export interface RecommendedModel { id: string; label: string; fileName: string; bytes: number; }
/** 中断后留在磁盘上的半成品，用来显示「继续下载」。 */
export interface PendingModelDownload { model: string; bytes: number; }

export interface LocalAiStatus {
  whisperAvailable: boolean;
  whisperModelPath: string | null;
  whisperModelSource: string | null;
  whisperModels: LocalWhisperModel[];
  recommendedWhisperModel: RecommendedModel;
  pendingWhisperDownload: PendingModelDownload | null;
  ollamaAvailable: boolean;
  ollamaModels: LocalModelInfo[];
  settings: KnowledgeSettings;
}

export interface ModelDownloadProgress {
  model: string;
  status: string;
  completed: number | null;
  total: number | null;
  error: string | null;
}

export interface KnowledgeIndexStatus {
  scopeKey: string;
  status: "not_built" | "stale" | "indexing" | "completed" | "failed";
  totalRecords: number;
  processedRecords: number;
  chunkCount: number;
  embeddingModel: string;
  lastError: string | null;
  updatedAt: string;
}

export interface KnowledgeReference {
  recordId: string;
  recordTitle: string;
  text: string;
  quoteText: string;
  segmentId: string | null;
  startMs: number | null;
  endMs: number | null;
}

export interface KnowledgeOverview {
  recordCount: number;
  transcriptCount: number;
  analyzedCount: number;
  decisions: KnowledgeReference[];
  actionItems: KnowledgeReference[];
}

export interface KnowledgeAnswerCitation {
  chunkId: string;
  recordId: string;
  recordTitle: string;
  quoteText: string;
  segmentId: string;
  startMs: number;
  endMs: number;
}

export interface KnowledgeAnswer {
  answer: string;
  citations: KnowledgeAnswerCitation[];
  /** 用户确认过的记忆条目引用（v0.8 记忆召回） */
  memoryCitations: MemoryAnswerCitation[];
  insufficientEvidence: boolean;
}

export interface McpAccessLog {
  toolName: string;
  recordId: string | null;
  projectId: string | null;
  calledAt: string;
}

export interface McpStatus {
  enabled: boolean;
  authorizedScope: string;
  executableAvailable: boolean;
  executablePath: string | null;
  recentCalls: McpAccessLog[];
}

export interface StoredAnalysis {
  id: string;
  recordId: string;
  sourceTranscriptVersionId: string;
  status: string;
  contentJson: string;
  provider: string;
  model: string;
  templateVersion: string;
  templateId: string | null;
  templateSnapshotJson: string;
  /** 生成本次分析时填写的「补充信息」；空串表示未填写。 */
  analysisInstruction: string;
  createdAt: string;
}

export interface AnalysisItem {
  id: string; // UUID
  recordId: string; // UUID
  text: string;
  citationSegmentIds: string[]; // 引用到的片段 UUID
}

export type JobStatus =
  | "queued"
  | "preparing"
  | "transcribing"
  | "analyzing"
  | "completed"
  | "failed";

/** 处理任务，与后端 ProcessingJob / processing_jobs 表一一对应 */
export interface ProcessingJob {
  id: string; // UUID
  recordId: string; // UUID
  jobType: JobType; // transcribe | analyze
  status: JobStatus;
  attemptCount: number;
  lastError: string | null;
  stage: string | null;
  progressCurrent: number;
  progressTotal: number;
  createdAt: string; // UTC ISO-8601
  updatedAt: string; // UTC ISO-8601
}

/** import_audio / import_document 命令返回 */
export interface IngestResult {
  recordId: string; // UUID
  hash: string; // SHA-256
  duplicate: boolean; // 是否命中既有 audio_hash
  durationMs: number;
  title: string;
}

/** import_chat_exports 返回的单条跳过明细 */
export interface ChatImportSkip {
  file: string;
  title: string | null;
  reason: string;
}

/** import_chat_exports 命令返回：逐会话导入结果 + 跳过明细 */
export interface ChatImportOutcome {
  imported: IngestResult[];
  skipped: ChatImportSkip[];
}

/** 扫描到的本机 Agent 会话 */
export interface DiscoveredSession {
  agent: "claude-code" | "codex";
  path: string;
  title: string;
  startedAt: string;
  sizeBytes: number;
  oversized: boolean;
}

/** 扫描到的 Agent 记忆/规则文件 */
export interface DiscoveredMemoryFile {
  agentLabel: string;
  path: string;
  sizeBytes: number;
}

/** scan_local_agents 命令返回 */
export interface AgentScanResult {
  sessions: DiscoveredSession[];
  memoryFiles: DiscoveredMemoryFile[];
}

/** import_agent_scans 的单个选中会话 */
export interface AgentSessionSelection {
  agent: "claude-code" | "codex";
  path: string;
}

export interface DeleteRecordsResult {
  deletedCount: number;
  fileCleanupFailures: string[];
}

/** 记忆引用的证据坐标：指向逐字稿片段，供「回听原声」使用 */
export interface MemoryCitationSource {
  recordId: string;
  recordTitle: string;
  segmentId: string;
  startMs: number;
  endMs: number;
}

/** 记忆引用：来自用户确认过的记忆条目，落点在记忆视图 */
export interface MemoryAnswerCitation {
  chunkId: string;
  itemId: string;
  itemType: string;
  topic: string;
  beforeText: string;
  afterText: string;
  occurredAt: string;
  snapshotId: string;
  quoteText: string;
  source: MemoryCitationSource | null;
}

/* -------------------------- external memory views -------------------------- */

/** Ollama 安装检测：CLI 是否可用、本机服务是否可达。 */
export interface OllamaInstallStatus {
  installed: boolean;
  running: boolean;
}

export interface ExternalAiSettings {
  transcriptionMode: "local" | "external";
  enabled: boolean;
  analysisProvider: string;
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  privacyConsentAt: string | null;
  /** Third-party ASR provider identifier. */
  transcriptionProvider: string;
  transcriptionBaseUrl: string;
  transcriptionModel: string;
  transcriptionHasApiKey: boolean;
  audioUploadConsentAt: string | null;
}

export interface ProviderCredentialField {
  key: string;
  label: string;
  placeholder: string;
  secret: boolean;
  help: string | null;
}

export interface ProviderCapability {
  baseUrl: string;
  recommendedModel: string;
  models: string[];
  supportsModelList: boolean;
  protocol: string;
  protocolHint: string;
  maxDurationMs: number | null;
  maxFileBytes: number | null;
  returnsTimestamps: boolean;
  returnsSpeakers: boolean;
  note: string | null;
}

export interface ProviderDefinition {
  id: string;
  label: string;
  description: string;
  capabilities: Array<"transcription" | "analysis">;
  credentialFields: ProviderCredentialField[];
  keyUrl: string | null;
  analysis: ProviderCapability | null;
  transcription: ProviderCapability | null;
}

export interface ProviderCatalog {
  version: number;
  providers: ProviderDefinition[];
}

/* ------------------------ 第三方连接诊断与验证状态 ------------------------ */

/** 诊断阶段：失败发生在哪一层。 */
export type DiagnosisStage =
  | "catalog"
  | "inference"
  | "model"
  | "protocol"
  | "quota"
  | "network"
  | "response"
  | "format"
  | "ok";

/** 建议动作：界面映射为中文文案与按钮。 */
export type SuggestedAction =
  | "refill_key"
  | "switch_model"
  | "check_account"
  | "check_network"
  | "retry"
  | "change_model_or_permission";

/** 一次草稿诊断的结构化结果（全部字段非敏感）。 */
export interface DiagnosisReport {
  target: "analysis" | "transcription";
  stage: DiagnosisStage;
  status: "passed" | "failed";
  model: string;
  httpStatus: number | null;
  errorCode: string | null;
  providerMessage: string | null;
  testedAt: string;
  suggestedAction: SuggestedAction;
  /** 仅通过时签发：一次性验证票据（saveAndVerify 时回传核销）。 */
  verificationToken: string | null;
}

/** 健康快照：最后一次真实验证的结果与配置指纹。 */
export interface ProviderHealthSnapshot {
  target: "analysis" | "transcription";
  providerId: string;
  baseUrl: string;
  model: string;
  credentialRevision: number;
  catalogVersion: number;
  stage: string;
  status: "passed" | "failed";
  errorCode: string | null;
  verifiedAt: string;
}

/** 「保存并验证」结果：partial=true 时前端必须重读后端真实状态。 */
export interface SaveAndVerifyOutcome {
  settings: ExternalAiSettings;
  saved: string[];
  rolledBack: string[];
  partial: boolean;
  health: ProviderHealthSnapshot;
}

/** v1.4 包7：批量导出结果——成功与跳过逐条如实回报。 */
export interface BulkExportResult {
  exported: ExportedPackage[];
  skipped: SkippedPackage[];
  destination: string;
}

export interface ExportedPackage {
  recordId: string;
  folder: string;
}

export interface SkippedPackage {
  recordId: string;
  reason: string;
}

/** 远端模型分组：分析首选 chat 候选，其余进「其他模型」折叠组。 */
export interface RemoteModelList {
  chatCandidates: string[];
  otherModels: string[];
  allUnclassified: boolean;
}

export type MemoryViewKind = "timeline" | "map" | "evolution" | "profile";
export type MemoryGenerationStatus = "generating" | "completed" | "partial" | "failed" | "cancelled";

export interface MemoryScope {
  kind: "all" | "project" | "unfiled";
  projectId: string | null;
}

export interface MemorySourceReference {
  recordId: string;
  segmentId: string | null;
  startMs: number | null;
  endMs: number | null;
  quoteText: string;
}

/** L3 个人总述：跨快照聚合的中文第一人称画像 */
export interface ProfileSummary {
  summary: string;
  stances: string[];
  preferences: string[];
  trajectory: string[];
  watching: string[];
}

/** get_memory_profile 命令返回 */
export interface ProfileSnapshot {
  id: string;
  status: string;
  isStale: boolean;
  model: string;
  errorMessage: string | null;
  updatedAt: string;
  profile: ProfileSummary | null;
}

export interface TimelineItem {
  id: string;
  occurredAt: string;
  itemType: string;
  title: string;
  summary: string;
  projectId: string | null;
  projectName: string | null;
  inferred: boolean;
  confidence: number | null;
  sources: MemorySourceReference[];
}

export interface MemoryNode {
  id: string;
  nodeType: string;
  label: string;
  summary: string;
  inferred: boolean;
  confidence: number | null;
  sources: MemorySourceReference[];
}

export interface MemoryEdge {
  id: string;
  sourceId: string;
  targetId: string;
  relation: string;
  inferred: boolean;
  confidence: number | null;
  sources: MemorySourceReference[];
}

export interface MemoryBranch {
  id: string;
  label: string;
  branchType: "project" | "theme" | "question" | "workflow" | string;
  projectId: string | null;
  parentId: string | null;
  order: number;
  inferred: boolean;
}

export interface GrowthNode {
  id: string;
  nodeType: string;
  label: string;
  summary: string;
  occurredAt: string;
  branchId: string;
  projectId: string | null;
  projectName: string | null;
  inferred: boolean;
  confidence: number | null;
  sources: MemorySourceReference[];
}

export interface GrowthEdge {
  id: string;
  sourceId: string;
  targetId: string;
  relation: string;
  inferred: boolean;
  confidence: number | null;
  sources: MemorySourceReference[];
}

export interface GrowthGraph {
  branches: MemoryBranch[];
  nodes: GrowthNode[];
  edges: GrowthEdge[];
  rangeStart: string | null;
  rangeEnd: string | null;
  generatedAt: string;
}

export interface EvolutionItem {
  id: string;
  topic: string;
  // 与后端 schema_contract 的英文枚举一致；显示层的中文标签见 lib/changeType.ts
  changeType: "added" | "supplemented" | "revised" | "overturned" | "merged" | "validated" | string;
  beforeText: string;
  afterText: string;
  reason: string;
  occurredAt: string;
  inferred: boolean;
  confidence: number | null;
  sources: MemorySourceReference[];
}

export interface MemorySnapshotResult {
  timelineItems: TimelineItem[];
  nodes: MemoryNode[];
  edges: MemoryEdge[];
  evolutionItems: EvolutionItem[];
  dormantQuestions: string[];
  stalledProjects: string[];
}

export interface MemorySnapshot {
  id: string;
  viewKind: MemoryViewKind;
  scope: MemoryScope;
  rangeStart: string | null;
  rangeEnd: string | null;
  status: MemoryGenerationStatus;
  provider: string;
  model: string;
  sourceRecordIds: string[];
  requestHash: string;
  result: MemorySnapshotResult;
  qualityWarning: string | null;
  errorMessage: string | null;
  isStale: boolean;
  version: number;
  createdAt: string;
  updatedAt: string;
}

export interface MemoryFeedback {
  id: string;
  snapshotId: string;
  itemId: string;
  decision: "confirmed" | "rejected" | string;
  note: string;
  createdAt: string;
  updatedAt: string;
}

export interface MemoryGenerationRequest {
  generationId: string;
  viewKind: MemoryViewKind;
  scope: MemoryScope;
  rangeStart: string | null;
  rangeEnd: string | null;
}

export interface MemoryGenerationJob {
  generationId: string;
  snapshotId: string | null;
  status: MemoryGenerationStatus;
  errorMessage: string | null;
  startedAt: string;
  updatedAt: string;
}

/* ----------------------------- v0.3.0：收件箱 / 词汇库 / 仪表盘 ----------------------------- */

export interface InboxWatchFolder {
  id: string;
  path: string;
  label: string;
  enabled: boolean;
  createdAt: string;
}

export type InboxFileStatus =
  | "pending"
  | "importing"
  | "imported"
  | "duplicate"
  | "skipped"
  | "failed";

export interface InboxSeenFile {
  id: string;
  sourceKind: "folder" | "volume" | string;
  sourcePath: string;
  filePath: string;
  fileName: string;
  fileSize: number;
  mtimeMs: number;
  sha256: string | null;
  status: InboxFileStatus | string;
  recordId: string | null;
  errorMessage: string | null;
  seenAt: string;
  updatedAt: string;
}

export interface InboxCounts {
  pending: number;
  imported: number;
  failed: number;
}

export interface InboxStatus {
  usbDetection: boolean;
  watchFolders: InboxWatchFolder[];
  counts: InboxCounts;
  recentFiles: InboxSeenFile[];
}

export interface SuggestedWatchFolder {
  label: string;
  path: string;
}

export interface Hotword {
  id: string;
  term: string;
  note: string;
  createdAt: string;
}

export interface OnboardingStatus {
  completed: boolean;
  completedAt: string | null;
  whisperReady: boolean;
  whisperModelPath: string | null;
  ollamaRunning: boolean;
  analysisModelReady: boolean;
  analysisModel: string;
  watchFolderCount: number;
  usbDetection: boolean;
}

export interface ActionDashboardItem {
  id: string;
  recordId: string;
  recordTitle: string;
  projectId: string | null;
  projectName: string | null;
  title: string;
  ownerText: string;
  dueText: string;
  status: "open" | "done" | string;
  sourceSegmentId: string | null;
  importedAt: string;
}

export interface OpenQuestionItem {
  text: string;
  citationSegmentIds: string[];
  recordId: string;
  recordTitle: string;
  importedAt: string;
}

export interface ActionDashboard {
  openCount: number;
  doneCount: number;
  items: ActionDashboardItem[];
  openQuestions: OpenQuestionItem[];
}

export interface RelatedRecord {
  recordId: string;
  title: string;
  similarity: number;
  projectId: string | null;
}

/* ----------------------------- v0.4.0：AI 伙伴 / 模板向导 / 产出文件夹 ----------------------------- */

export type DockMode = "summary" | "creation" | "inspire" | "free";

export interface DockChat {
  id: string;
  title: string;
  engine: "local" | "external" | string;
  createdAt: string;
  updatedAt: string;
}

export interface DockMessage {
  id: string;
  chatId: string;
  role: "user" | "assistant" | string;
  content: string;
  mode: DockMode | string;
  createdAt: string;
}

export interface DockReply {
  chat: DockChat;
  userMessage: DockMessage;
  assistantMessage: DockMessage;
}

export interface DockStatus {
  chat: DockChat | null;
  messages: DockMessage[];
  externalAvailable: boolean;
}

export interface TemplateDraftSection {
  key: string;
  title: string;
  format: "paragraph" | "list" | string;
  instruction: string;
}

export interface TemplateDraft {
  name: string;
  description: string;
  sections: TemplateDraftSection[];
}

export interface OutputFile {
  fileName: string;
  path: string;
  size: number;
  modifiedAt: string;
}

export interface OutputStatus {
  folder: string | null;
  autoExportAnalysis: boolean;
  recentFiles: OutputFile[];
}

export interface AppInfo {
  version: string;
  libraryPath: string;
}

/** get_disk_space_status 返回：资料库所在卷的可用空间与提醒阈值。 */
export interface DiskSpaceStatus {
  availableBytes: number;
  lowSpaceThresholdBytes: number;
}

/** get_storage_report 返回：资料库分类占用 + 可清理预览。 */
export interface StorageReport {
  libraryPath: string;
  totalBytes: number;
  audioBytes: number;
  rawBytes: number;
  modelsBytes: number;
  exportsBytes: number;
  databaseBytes: number;
  availableBytes: number;
  /** 低空间提醒阈值（后端下发，前端不硬编码）。 */
  lowSpaceThresholdBytes: number;
  /** 可再生的中间文件体量（预览值，清理前不删除）。 */
  cleanupBytes: number;
  cleanupFiles: number;
}

/** cleanup_storage 返回：本次释放的体量。 */
export interface StorageCleanupResult {
  removedBytes: number;
  removedFiles: number;
}

export interface SpeakerSummary {
  label: string;
  segmentCount: number;
}

export type TranscriptionEngineId = "auto" | "sensevoice" | "embedded" | "whisperx";

export interface TranscriptionEngineStatus {
  engine: "embedded" | "whisperx" | "sensevoice" | "auto" | string;
  whisperxAvailable: boolean;
  whisperxPath: string | null;
  hfTokenSet: boolean;
  sensevoiceAvailable: boolean;
  sensevoiceModelPath: string | null;
}
