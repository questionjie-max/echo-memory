/**
 * 「AI 模型」tab：转写、分析、纪要、知识索引。
 *
 * 统一规则：本机模型只有四种状态——未下载 / 下载中 / 已下载 / 已启用。
 * 点已下载的行就是启用；第三方是同一张卡里的另一个选项。
 */
import { useEffect, useState } from "react";
import type {
  AudioPreprocessorStatus,
  DiagnosisReport,
  ExternalAiSettings,
  KnowledgeSettings,
  LocalAiStatus,
  MinutesMode,
  ProviderCatalog,
  ProviderHealthSnapshot,
  RemoteModelList,
  SaveAndVerifyOutcome,
  TranscriptionEngineId,
  TranscriptionEngineStatus,
} from "../shared/types";
import {
  ANALYSIS_MODEL_SUGGESTIONS,
  ASR_COPY,
  MINUTES_MODEL_SUGGESTIONS,
} from "../lib/model-catalog";
import { OllamaModelList, whisperModelTitle } from "./ModelList";
import { ModelChoiceList, type ModelChoice } from "./ModelChoiceList";
import {
  Button,
  Card,
  Collapsible,
  Field,
  List,
  ListRow,
  Pill,
  Segmented,
  Stack,
  StatusPill,
  VerifyStatusPill,
} from "./SettingsKit";
import ProviderConnectionForm, {
  type ProviderCommit,
  type ProviderDiagnoseDraft,
  type ProviderSaveAndVerifyDraft,
  type ProviderTarget,
} from "./ProviderConnectionForm";
import { deriveVerifyState, failedDescription, verifiedDescription } from "../lib/verify-state";
import { PlusIcon } from "./icons";
import { formatBytes, type DownloadState, type DownloadKind } from "./useModelDownloads";

const LANGUAGES = [
  ["zh", "中文"],
  ["auto", "自动检测"],
  ["en", "英语"],
  ["ja", "日语"],
  ["ko", "韩语"],
  ["fr", "法语"],
  ["de", "德语"],
  ["es", "西班牙语"],
];

const SENSEVOICE_ID = "sensevoice-small-int8";

export interface AiModelSettingsProps {
  status: LocalAiStatus;
  preprocessor: AudioPreprocessorStatus | null;
  engine: TranscriptionEngineStatus | null;
  external: ExternalAiSettings | null;
  catalog: ProviderCatalog | null;
  downloads: Record<string, DownloadState>;
  busy: boolean;
  onSaveSettings: (patch: Partial<KnowledgeSettings>) => void;
  onStartDownload: (kind: DownloadKind, model: string) => void;
  onCancelDownload: (model: string) => void;
  onSwitchEngine: (next: TranscriptionEngineId) => void;
  /** 选 Whisper 文件：保存路径并切到 embedded，一次完成。 */
  onSelectWhisperModel: (path: string) => void;
  onSaveHfToken: (token: string) => void;
  onClearHfToken: () => void;
  onChooseWhisperFile: () => void;
  onSaveExternal: (patch: Partial<ExternalAiSettings>) => Promise<void>;
  onCommitProvider: (target: ProviderTarget, draft: ProviderCommit) => Promise<void>;
  onClearProviderCredentials: (target: ProviderTarget) => Promise<void>;
  onReuseProviderCredentials: (
    target: ProviderTarget,
    draft: Omit<ProviderCommit, "credentials" | "consentAt">,
  ) => Promise<void>;
  onRevealProviderCredentials: (
    target: ProviderTarget,
    providerId: string,
  ) => Promise<Record<string, string>>;
  onListProviderModels: (
    target: ProviderTarget,
    providerId: string,
    baseUrl: string,
    apiKey: string | null,
  ) => Promise<RemoteModelList>;
  /** 草稿诊断（不落盘）；通过时返回一次性验证票据。 */
  onDiagnoseProvider: (
    target: ProviderTarget,
    draft: ProviderDiagnoseDraft,
  ) => Promise<DiagnosisReport>;
  /** 保存并验证：先核销票据再提交；验证失败原配置不变。 */
  onSaveAndVerifyProvider: (
    target: ProviderTarget,
    draft: ProviderSaveAndVerifyDraft,
  ) => Promise<SaveAndVerifyOutcome>;
  /** 验证当前已保存配置（结果写入健康快照）。 */
  onVerifySavedProvider: (target: ProviderTarget) => Promise<DiagnosisReport>;
  /** 两个槽位的健康快照（null = 尚未验证过）。 */
  providerHealth: {
    analysis: ProviderHealthSnapshot | null;
    transcription: ProviderHealthSnapshot | null;
  };
  /** 两个槽位的凭据修订号（与快照比对判定「需重新验证」）。 */
  credentialRevisions: { analysis: number; transcription: number };
  catalogVersion: number;
  onRefresh: () => void;
  onOpenKnowledge: () => void;
  /** 打开「分析设置」发起面板；不传则不显示入口按钮。 */
  onOpenAnalysisSetup?: () => void;
  error: string | null;
}

export default function AiModelSettings(props: AiModelSettingsProps) {
  const { status, engine, external, downloads, busy } = props;
  const settings = status.settings;
  const recommended = status.recommendedWhisperModel;
  const recommendedDownload = downloads[recommended.id];
  const senseVoiceDownload = downloads[SENSEVOICE_ID];
  const transcriptionMode = external?.transcriptionMode ?? "local";
  const [analysisMode, setAnalysisMode] = useState<"local" | "external">(
    external?.enabled ? "external" : "local",
  );
  const asrReady = Boolean(
    transcriptionMode === "external" &&
      external &&
      !["", "none"].includes(external.transcriptionProvider) &&
      external.transcriptionBaseUrl.trim() &&
      external.transcriptionModel.trim() &&
      external.transcriptionHasApiKey &&
      external.audioUploadConsentAt,
  );
  const externalAccountReady = externalAccountReadyValue(external);
  const externalAnalysisReady = Boolean(external?.enabled && externalAccountReady);
  const localAnalysisReady = Boolean(
    status.ollamaAvailable &&
      status.ollamaModels.some((model) => model.name === settings.analysisModel),
  );
  const currentAnalysisReady =
    analysisMode === "external" ? externalAnalysisReady : localAnalysisReady;
  const [whisperxGuide, setWhisperxGuide] = useState(false);
  const engineId = (engine?.engine ?? "auto") as TranscriptionEngineId;
  const whisperxActive = engineId === "whisperx" && Boolean(engine?.whisperxAvailable);
  const whisperxDetailVisible = whisperxGuide || whisperxActive;
  const anyDownloadRunning = Object.values(downloads).some(
    (download) => download.phase === "running",
  );

  // 纪要：tab 是界面状态，真正生效的是 settings.minutesMode。
  const persistedMinutesMode = settings.minutesMode || "follow";
  const [minutesTab, setMinutesTab] = useState<MinutesMode>(persistedMinutesMode);
  const [minutesNotice, setMinutesNotice] = useState<string | null>(null);
  useEffect(() => {
    setMinutesTab(persistedMinutesMode);
  }, [persistedMinutesMode]);

  useEffect(() => {
    if (external?.enabled) setAnalysisMode("external");
  }, [external?.enabled]);

  const senseVoiceInstalled = Boolean(
    engine?.sensevoiceAvailable || senseVoiceDownload?.phase === "done",
  );
  const recommendedInstalled = Boolean(
    status.whisperModels.some(
      (model) => model.path.split("/").pop() === recommended.fileName,
    ) || recommendedDownload?.phase === "done",
  );
  const engineReady = transcriptionSelectionReady(
    engineId,
    engine,
    status.whisperAvailable,
    settings.transcriptionLanguage,
  );
  const minutesLocalModel = settings.minutesModel || settings.analysisModel;
  const minutesExternalModel = settings.minutesExternalModel || external?.model || "";
  const customExternalProvider = external?.analysisProvider === "custom";
  const localMinutesReady = Boolean(
    status.ollamaAvailable &&
      status.ollamaModels.some((model) => model.name === minutesLocalModel),
  );
  const followMinutesReady = Boolean(
    external?.enabled ? externalAccountReady : localAnalysisReady,
  );
  const minutesReady =
    persistedMinutesMode === "follow"
      ? followMinutesReady
      : persistedMinutesMode === "local"
        ? localMinutesReady
        : externalAccountReady;

  function switchMinutesTab(next: MinutesMode) {
    setMinutesNotice(null);
    setMinutesTab(next);
    if (next === "external" && !externalAccountReady) {
      setMinutesNotice(
        "还没有可用的云端文本账号。先在「分析」的「第三方」里配置并验证；纪要不重复保存 Key。",
      );
      return;
    }
    if (next === "local") {
      props.onSaveSettings({
        minutesMode: "local",
        minutesModel: settings.minutesModel || settings.analysisModel,
      });
      return;
    }
    props.onSaveSettings({ minutesMode: next });
  }

  function asrChoices(): ModelChoice[] {
    const choices: ModelChoice[] = [
      {
        id: "auto",
        title: ASR_COPY.auto.title,
        badge: ASR_COPY.auto.badge,
        hint: ASR_COPY.auto.hint,
        installed: true,
        active: engineId === "auto",
        hideDownloadedBadge: true,
        onActivate: () => props.onSwitchEngine("auto"),
        note: autoSelectionNote(senseVoiceInstalled, status.whisperAvailable),
      },
      {
        id: "sensevoice",
        title: ASR_COPY.sensevoice.title,
        badge: ASR_COPY.sensevoice.badge,
        hint: ASR_COPY.sensevoice.hint,
        sizeLabel: ASR_COPY.sensevoice.sizeLabel,
        installed: senseVoiceInstalled,
        active: engineId === "sensevoice" && senseVoiceInstalled,
        download: senseVoiceDownload,
        onDownload: () => props.onStartDownload("sensevoice", SENSEVOICE_ID),
        onCancel: () => props.onCancelDownload(SENSEVOICE_ID),
        onActivate: () => props.onSwitchEngine("sensevoice"),
        disabled: otherDownloadRunning(downloads, SENSEVOICE_ID),
        disabledHint: "另一个模型正在下载",
        note:
          engineId === "auto" && senseVoiceInstalled
            ? "自动模式下，中文/粤语会用它。"
            : undefined,
      },
    ];

    for (const model of status.whisperModels) {
      choices.push({
        id: `whisper:${model.path}`,
        title: whisperModelTitle(model, recommended),
        badge: ASR_COPY.whisper.badge,
        hint: ASR_COPY.whisper.hint,
        sizeLabel: formatBytes(model.size),
        installed: true,
        active: engineId === "embedded" && status.whisperModelPath === model.path,
        onActivate: () => props.onSelectWhisperModel(model.path),
        titleAttr: model.path,
        note: engineId === "auto" ? "自动模式下，其他语言会用它。" : undefined,
      });
    }

    if (!recommendedInstalled) {
      const partial = status.pendingWhisperDownload;
      const resuming = Boolean(partial && partial.bytes > 0);
      choices.push({
        id: recommended.id,
        title: recommended.label,
        badge: "推荐",
        hint: resuming
          ? `已下载 ${formatBytes(partial?.bytes ?? 0)}，可以接着下`
          : "多语言、词汇库热词、兼容回退；中文长录音可能产生局部幻觉。",
        sizeLabel: formatBytes(recommended.bytes),
        installed: false,
        active: false,
        download: recommendedDownload,
        downloadLabel: resuming ? "继续下载" : undefined,
        onDownload: () => props.onStartDownload("whisper", recommended.id),
        onCancel: () => props.onCancelDownload(recommended.id),
        disabled: otherDownloadRunning(downloads, recommended.id),
        disabledHint: "另一个模型正在下载",
      });
    }

    choices.push({
      id: "whisperx",
      title: ASR_COPY.whisperx.title,
      badge: ASR_COPY.whisperx.badge,
      hint: ASR_COPY.whisperx.hint,
      installed: Boolean(engine?.whisperxAvailable),
      active: whisperxActive,
      hideDownloadedBadge: true,
      onActivate: engine?.whisperxAvailable
        ? () => props.onSwitchEngine("whisperx")
        : undefined,
      actionLabel: engine?.whisperxAvailable ? undefined : "查看安装方法",
      onAction: () => setWhisperxGuide(true),
    });

    return choices;
  }

  return (
    <Stack>
      <p className="em-hint">
        {summary(status, engine, transcriptionMode, analysisMode, external, props.catalog)}
      </p>

      {/* ---------------- 转写 ---------------- */}
      <Card
        title="转写"
        description={
          transcriptionMode === "local"
            ? "把录音变成文字。音频只在这台机器上处理，不上传。"
            : "把录音上传给第三方服务商，返回逐字稿。"
        }
        status={
          transcriptionMode === "external" ? (
            <ExternalVerifyPill
              target="transcription"
              settings={external}
              health={props.providerHealth.transcription}
              credentialRevision={props.credentialRevisions.transcription}
              catalogVersion={props.catalogVersion}
              fallbackState={asrReady ? "unverified" : "unconfigured"}
            />
          ) : (
            <StatusPill
              ok={engineReady}
              okText="可用"
              badText={engineId === "whisperx" ? "未安装" : "缺模型"}
            />
          )
        }
      >
        <Segmented
          label="转写方式"
          value={transcriptionMode}
          onChange={(next) => {
            void props.onSaveExternal({ transcriptionMode: next }).catch(() => undefined);
          }}
          options={[
            { value: "local", label: "本机", hint: "音频只在本机处理，不上传。" },
            { value: "external", label: "第三方", hint: "选择服务商并粘贴凭据，地址与模型自动配置。" },
          ]}
        />
        {transcriptionMode === "local" ? (
          <>
            <ModelChoiceList
              choices={asrChoices()}
              ariaLabel="转写模型"
              hint="点已下载的模型即可启用；转写同一时间只用一个方案。"
            />
            {settings.transcriptionLanguage === "auto" && (
              <p className="em-hint">
                当前语言是「自动检测」：自动模式会走 Whisper；要优先用 SenseVoice，请把转写语言设为中文/粤语。
              </p>
            )}
            <Button variant="dashed" onClick={props.onChooseWhisperFile}>
              <PlusIcon size={14} /> 使用本机已有的 GGML 模型文件…
            </Button>
            {whisperxDetailVisible && (
              <Collapsible
                title="配置说话人分离（实验特性，3 步）"
                open={whisperxDetailVisible}
                onToggle={setWhisperxGuide}
              >
                <ol className="whisperx-setup-steps">
                  <li>
                    <div className="em-card-foot">
                      <strong>1. 安装并检测 WhisperX</strong>
                      <StatusPill
                        ok={Boolean(engine?.whisperxAvailable)}
                        okText="已完成"
                        badText="未完成"
                      />
                    </div>
                    <p className="em-hint">
                      {engine?.whisperxAvailable
                        ? "已检测到 whisperx，可继续下一步。"
                        : "未检测到 whisperx。把下面这条命令复制到「终端」App 里运行即可，全程约几分钟，装好后回来点「重新检测」。"}
                    </p>
                    <code>uv tool install --python 3.11 whisperx</code>
                    <p className="em-hint">
                      上面的命令需要先装 uv（uv 官方安装器，复制进终端运行：
                      <code>curl -LsS https://astral.sh/uv/install.sh | sh</code>）。
                      装不上也没关系，whisperX 是可选的实验功能，用默认内嵌引擎一样能转写，只是不区分说话人。
                    </p>
                    <div className="em-card-actions" style={{ marginTop: 8 }}>
                      {whisperxActive && (
                        <Button onClick={() => props.onSwitchEngine("embedded")}>先切回内嵌引擎</Button>
                      )}
                      <Button onClick={props.onRefresh}>重新检测</Button>
                    </div>
                  </li>
                  <li>
                    <div className="em-card-foot">
                      <strong>2. 授权三个模型</strong>
                      <StatusPill ok={false} okText="已完成" badText="待确认" />
                    </div>
                    <p className="em-hint">
                      登录 Hugging Face，在下列模型页逐一同意使用条款：
                    </p>
                    {[
                      "pyannote/speaker-diarization-community-1",
                      "pyannote/segmentation-3.0",
                      "pyannote/speaker-diarization-3.1",
                    ].map((model) => (
                      <div className="whisperx-model-row" key={model}>
                        <code>{model}</code>
                        <Button
                          variant="quiet"
                          onClick={() => void navigator.clipboard?.writeText(model)}
                        >
                          复制
                        </Button>
                      </div>
                    ))}
                  </li>
                  <li>
                    <div className="em-card-foot">
                      <strong>3. 保存 HuggingFace Token</strong>
                      <StatusPill
                        ok={Boolean(engine?.hfTokenSet)}
                        okText="已完成"
                        badText="未完成"
                      />
                    </div>
                    <Field
                      label="HuggingFace Token"
                      hint={
                        engine?.hfTokenSet
                          ? "已保存在 macOS 钥匙串里，不会回显。"
                          : "创建 Read 权限 Token 后填写。"
                      }
                    >
                      <HfTokenInput
                        busy={busy}
                        configured={Boolean(engine?.hfTokenSet)}
                        onSave={props.onSaveHfToken}
                        onClear={props.onClearHfToken}
                      />
                    </Field>
                  </li>
                </ol>
              </Collapsible>
            )}
          </>
        ) : external && props.catalog ? (
          <>
            {!asrReady && (
              <p className="em-note warn">
                转写方式已切到第三方，但账号还没配齐；保存并验证之前，转写仍会退回本机。
              </p>
            )}
            <ProviderConnectionForm
              target="transcription"
              catalog={props.catalog}
              settings={external}
              busy={busy}
              actionLabel="保存并验证"
              onCommit={(draft) => props.onCommitProvider("transcription", draft)}
              onClearCredentials={() =>
                props.onClearProviderCredentials("transcription")
              }
              onReuseCredentials={(draft) =>
                props.onReuseProviderCredentials("transcription", draft)
              }
              onRevealCredentials={(providerId) =>
                props.onRevealProviderCredentials("transcription", providerId)
              }
              onListModels={(input) =>
                props.onListProviderModels(
                  "transcription",
                  input.providerId,
                  input.baseUrl,
                  input.apiKey,
                )
              }
              onDiagnose={(draft) => props.onDiagnoseProvider("transcription", draft)}
              onSaveAndVerify={(draft) => props.onSaveAndVerifyProvider("transcription", draft)}
              onVerifySaved={() => props.onVerifySavedProvider("transcription")}
              health={props.providerHealth.transcription}
              credentialRevision={props.credentialRevisions.transcription}
              catalogVersion={props.catalogVersion}
            />
          </>
        ) : (
          <p className="em-empty">正在读取服务商目录…</p>
        )}

        <Field label="转写语言">
          <select
            className="em-select"
            value={settings.transcriptionLanguage}
            onChange={(event) => props.onSaveSettings({ transcriptionLanguage: event.target.value })}
          >
            {LANGUAGES.map(([value, label]) => (
              <option value={value} key={value}>
                {label}
              </option>
            ))}
          </select>
        </Field>

        <p className="em-hint">
          {preprocessorText(props.preprocessor)}
        </p>
      </Card>

      {/* ---------------- 分析 ---------------- */}
      <Card
        title="分析"
        description="把逐字稿变成摘要、决策和待办。本机用 Ollama，第三方用你选择的文本模型。"
        status={
          analysisMode === "external" ? (
            <ExternalVerifyPill
              target="analysis"
              settings={external}
              health={props.providerHealth.analysis}
              credentialRevision={props.credentialRevisions.analysis}
              catalogVersion={props.catalogVersion}
              fallbackState={externalAnalysisReady ? "unverified" : "unconfigured"}
            />
          ) : (
            <StatusPill
              ok={currentAnalysisReady}
              okText="可用"
              badText={status.ollamaAvailable ? "缺模型" : "未运行"}
            />
          )
        }
        actions={
          props.onOpenAnalysisSetup ? (
            <Button onClick={props.onOpenAnalysisSetup}>配置分析…</Button>
          ) : undefined
        }
      >
        <Segmented
          label="分析方式"
          value={analysisMode}
          onChange={(next) => {
            const previous = analysisMode;
            setAnalysisMode(next);
            if (next === "local") {
              void props
                .onSaveExternal({ enabled: false })
                .catch(() => setAnalysisMode(previous));
            } else if (externalAccountReady) {
              void props
                .onSaveExternal({ enabled: true })
                .catch(() => setAnalysisMode(previous));
            }
          }}
          options={[
            { value: "local", label: "本机", hint: "使用本机 Ollama，逐字稿不离开设备。" },
            { value: "external", label: "第三方", hint: "选择服务商并粘贴凭据，地址与推荐模型自动配置。" },
          ]}
        />
        {analysisMode === "local" ? (
          <>
            {!status.ollamaAvailable && (
              <p className="em-note warn">
                没有检测到 Ollama 服务。装好并启动 Ollama（ollama.com）之后，点「重新检测」。
              </p>
            )}
            <OllamaModelList
              models={status.ollamaModels}
              selected={settings.analysisModel}
              suggestions={ANALYSIS_MODEL_SUGGESTIONS}
              downloads={downloads}
              available={status.ollamaAvailable}
              role="analysis"
              onSelect={(name) => props.onSaveSettings({ analysisModel: name })}
              onDownload={(name) => props.onStartDownload("ollama", name)}
              onCancel={props.onCancelDownload}
              disabled={anyDownloadRunning}
              disabledHint="另一个模型正在下载"
            />
            <div className="em-card-foot">
              <span className="em-hint">本地模型不需要 API Key 和接口地址。</span>
              <Button onClick={props.onRefresh}>重新检测</Button>
            </div>
          </>
        ) : external && props.catalog ? (
          <>
            {!externalAccountReady && (
              <p className="em-note warn">
                还没有可用的云端分析账号。填完服务商、Key 并「保存并验证」后才会启用。
              </p>
            )}
            {externalAccountReady && !external?.enabled && (
              <p className="em-hint">
                账号已配置完整；点「保存并验证」或重新选择第三方即可启用云端分析。
              </p>
            )}
            <ProviderConnectionForm
              target="analysis"
              catalog={props.catalog}
              settings={external}
              busy={busy}
              actionLabel="保存并验证"
              onCommit={(draft) => props.onCommitProvider("analysis", draft)}
              onClearCredentials={() => props.onClearProviderCredentials("analysis")}
              onReuseCredentials={(draft) =>
                props.onReuseProviderCredentials("analysis", draft)
              }
              onRevealCredentials={(providerId) =>
                props.onRevealProviderCredentials("analysis", providerId)
              }
              onListModels={(input) =>
                props.onListProviderModels(
                  "analysis",
                  input.providerId,
                  input.baseUrl,
                  input.apiKey,
                )
              }
              onDiagnose={(draft) => props.onDiagnoseProvider("analysis", draft)}
              onSaveAndVerify={(draft) => props.onSaveAndVerifyProvider("analysis", draft)}
              onVerifySaved={() => props.onVerifySavedProvider("analysis")}
              health={props.providerHealth.analysis}
              credentialRevision={props.credentialRevisions.analysis}
              catalogVersion={props.catalogVersion}
            />
          </>
        ) : (
          <p className="em-empty">正在读取服务商目录…</p>
        )}
      </Card>

      {/* ---------------- 纪要 ---------------- */}
      <Card
        title="纪要"
        description="把逐字稿整理成议题、结论和待办。默认跟随分析，也可以单独选本机或第三方模型。"
        status={
          <StatusPill
            ok={minutesReady}
            okText="可用"
            badText={
              persistedMinutesMode === "external" && !externalAccountReady
                ? "未配置"
                : status.ollamaAvailable
                  ? "缺模型"
                  : "未运行"
            }
          />
        }
      >
        <Segmented
          label="纪要来源"
          value={minutesTab}
          onChange={switchMinutesTab}
          options={[
            { value: "follow", label: "跟随分析", hint: "分析换模型时，纪要跟着换。" },
            { value: "local", label: "本机", hint: "用本机 Ollama，逐字稿不离开设备。" },
            { value: "external", label: "第三方", hint: "复用分析账号，只选择纪要模型。" },
          ]}
        />
        {minutesNotice && (
          <p className="em-note warn" role="status">
            {minutesNotice}
          </p>
        )}
        {minutesTab !== "external" && !status.ollamaAvailable && (
          <>
            <p className="em-note warn">
              没有检测到 Ollama 服务；本机纪要需要它。装好并启动后点「重新检测」。
            </p>
            <div className="em-card-actions">
              <Button onClick={props.onRefresh}>重新检测</Button>
            </div>
          </>
        )}
        {minutesTab === "external" &&
          externalAccountReady &&
          persistedMinutesMode !== "external" && (
            <div className="em-card-actions">
              <Button
                variant="primary"
                onClick={() => props.onSaveSettings({ minutesMode: "external" })}
              >
                启用云端纪要
              </Button>
            </div>
          )}

        {minutesTab === "follow" && (
          <List>
            <ListRow
              state="done"
              selected
              onSelect={() => undefined}
              title="跟随分析"
              badge={<Pill tone="accent">已启用</Pill>}
              meta={
                external?.enabled
                  ? `当前使用 ${providerLabel(props.catalog, external.analysisProvider)} · ${external.model}`
                  : `当前使用本机 Ollama · ${settings.analysisModel}`
              }
            />
          </List>
        )}

        {minutesTab === "local" && (
          <OllamaModelList
            models={status.ollamaModels}
            selected={minutesLocalModel}
            suggestions={MINUTES_MODEL_SUGGESTIONS}
            downloads={downloads}
            available={status.ollamaAvailable}
            role="analysis"
            hint="点已下载的模型即可启用；不单独选择时跟随分析模型。"
            onSelect={(name) =>
              props.onSaveSettings({ minutesMode: "local", minutesModel: name })
            }
            onDownload={(name) => props.onStartDownload("ollama", name)}
            onCancel={props.onCancelDownload}
            disabled={anyDownloadRunning}
            disabledHint="另一个模型正在下载"
          />
        )}

        {minutesTab === "external" && (
          <>
            {!externalAccountReady ? (
              <p className="em-note warn">
                还没有可用的云端文本账号。先在「分析」的「第三方」里配置并验证；
                纪要与分析共用同一份 Key，不重复保存凭据。
              </p>
            ) : (
              <>
                <p className="em-hint">
                  使用 {providerLabel(props.catalog, external?.analysisProvider ?? "")} 的账号与 Key，
                  只换模型；生成纪要时会把逐字稿发给同一服务商。
                </p>
                <Field
                  label="纪要模型"
                  hint={
                    customExternalProvider
                      ? "自定义接口没有模型目录，直接填模型 ID；留空则跟随分析模型。"
                      : undefined
                  }
                >
                  {customExternalProvider ? (
                    <input
                      key={minutesExternalModel}
                      className="em-input"
                      defaultValue={minutesExternalModel}
                      placeholder="例如 deepseek-chat"
                      onBlur={(event) => {
                        const value = event.target.value.trim();
                        if (value !== minutesExternalModel) {
                          props.onSaveSettings({
                            minutesMode: "external",
                            minutesExternalModel: value,
                          });
                        }
                      }}
                      onKeyDown={(event) => {
                        if (event.key === "Enter") event.currentTarget.blur();
                      }}
                    />
                  ) : (
                    <select
                      className="em-select"
                      value={minutesExternalModel}
                      onChange={(event) =>
                        props.onSaveSettings({
                          minutesMode: "external",
                          minutesExternalModel: event.target.value,
                        })
                      }
                    >
                      {externalModelOptions(props.catalog, external, minutesExternalModel).map(
                        (model) => (
                          <option value={model} key={model}>
                            {model}
                          </option>
                        ),
                      )}
                    </select>
                  )}
                </Field>
              </>
            )}
          </>
        )}
      </Card>

      {/* ---------------- 知识索引 ---------------- */}
      <Card
        title="知识索引"
        description="把逐字稿切块并向量化，让「跨全部录音」的问答和检索成为可能。"
        status={<StatusPill ok={status.ollamaAvailable} okText="可用" badText="未运行" />}
      >
        <OllamaModelList
          models={status.ollamaModels}
          selected={settings.embeddingModel}
          suggestions={[{ name: settings.embeddingModel, hint: "当前的记忆检索引擎" }]}
          downloads={downloads}
          available={status.ollamaAvailable}
          role="embedding"
          onSelect={(name) => props.onSaveSettings({ embeddingModel: name })}
          onDownload={(name) => props.onStartDownload("ollama", name)}
          onCancel={props.onCancelDownload}
          disabled={anyDownloadRunning}
          disabledHint="另一个模型正在下载"
        />
        <div className="em-card-foot">
          <span className="em-hint">换记忆检索引擎会让已有索引失效，需要重建。</span>
          <Button onClick={props.onOpenKnowledge}>去重建索引</Button>
        </div>
      </Card>

      {props.error && <p className="em-note err" role="alert">{props.error}</p>}
    </Stack>
  );
}

function otherDownloadRunning(
  downloads: Record<string, DownloadState>,
  currentModel: string,
): boolean {
  return Object.values(downloads).some(
    (download) => download.phase === "running" && download.model !== currentModel,
  );
}

function isChineseLanguage(language: string): boolean {
  return language.startsWith("zh") || language.startsWith("yue");
}

function transcriptionSelectionReady(
  engineId: TranscriptionEngineId,
  engine: TranscriptionEngineStatus | null,
  whisperAvailable: boolean,
  language: string,
): boolean {
  switch (engineId) {
    case "auto":
      if (language === "auto") return whisperAvailable;
      return isChineseLanguage(language)
        ? Boolean(engine?.sensevoiceAvailable) || whisperAvailable
        : whisperAvailable;
    case "sensevoice":
      return Boolean(engine?.sensevoiceAvailable);
    case "embedded":
      return whisperAvailable;
    case "whisperx":
      return Boolean(engine?.whisperxAvailable);
  }
}

function autoSelectionNote(senseVoiceInstalled: boolean, whisperAvailable: boolean): string | undefined {
  if (!senseVoiceInstalled && whisperAvailable) {
    return "SenseVoice 未下载：中文暂时回退 Whisper。";
  }
  if (!whisperAvailable && senseVoiceInstalled) {
    return "Whisper 未下载：非中文录音暂时不可用。";
  }
  return undefined;
}

function externalAccountReadyValue(external: ExternalAiSettings | null): boolean {
  return Boolean(
    external?.hasApiKey &&
      external.privacyConsentAt &&
      external.baseUrl.trim() &&
      external.model.trim() &&
      external.analysisProvider.trim() &&
      external.analysisProvider !== "none",
  );
}

function HfTokenInput({
  busy,
  configured,
  onSave,
  onClear,
}: {
  busy: boolean;
  configured: boolean;
  onSave: (token: string) => void;
  onClear: () => void;
}) {
  const [token, setToken] = useState("");
  return (
    <div className="em-field-row">
      <input
        className="em-input"
        type="password"
        value={token}
        autoComplete="new-password"
        placeholder={configured ? "填写新 Token 可覆盖旧的" : "hf_xxx（仅保存，不回显）"}
        onChange={(event) => setToken(event.target.value)}
      />
      <div className="em-card-actions">
        <Button variant="ghost" disabled={busy || !token.trim()} onClick={() => { onSave(token.trim()); setToken(""); }}>
          保存
        </Button>
        <Button variant="danger" disabled={busy || !configured} onClick={onClear}>
          清除
        </Button>
      </div>
    </div>
  );
}

/** 一行说清现在到底能不能用、用的是谁。 */
function summary(
  status: LocalAiStatus,
  engine: TranscriptionEngineStatus | null,
  transcriptionMode: "local" | "external",
  analysisMode: "local" | "external",
  external: ExternalAiSettings | null,
  catalog: ProviderCatalog | null,
): string {
  const transcription = transcriptionMode === "local"
    ? engine?.engine === "sensevoice" && engine.sensevoiceAvailable
      ? "SenseVoice · 中文引擎已就绪"
      : engine?.engine === "auto"
        ? "自动 · 中文 SenseVoice / 其他语言 Whisper"
        : status.whisperAvailable
          ? `${engine?.engine === "whisperx" ? "whisperX" : "Whisper"} · ${status.whisperModelPath?.split("/").pop() ?? "已就绪"}`
          : "本机转写待配置"
    : external &&
        !["", "none"].includes(external.transcriptionProvider) &&
        external.transcriptionHasApiKey &&
        external.audioUploadConsentAt
      ? `${providerLabel(catalog, external.transcriptionProvider)} · ${external.transcriptionModel || "待配置"}`
      : "第三方转写待配置";
  const analysis = analysisMode === "local"
    ? `${status.ollamaAvailable ? "本机 Ollama" : "Ollama 未运行"} · ${status.settings.analysisModel}`
    : externalAccountReadyValue(external) && external?.enabled
      ? `${providerLabel(catalog, external?.analysisProvider ?? "")} · ${external?.model || "待配置"}`
      : "第三方分析待配置";
  const minutes = minutesSummary(status, external, catalog);
  return `转写 ${transcription} ｜ 分析 ${analysis} ｜ 纪要 ${minutes} ｜ 索引 ${status.settings.embeddingModel}`;
}

function minutesSummary(
  status: LocalAiStatus,
  external: ExternalAiSettings | null,
  catalog: ProviderCatalog | null,
): string {
  const settings = status.settings;
  const mode = settings.minutesMode || "follow";
  if (mode === "follow") {
    if (external?.enabled) {
      return `${providerLabel(catalog, external?.analysisProvider ?? "")} · ${external?.model || "待配置"}`;
    }
    return `跟随分析 · ${status.settings.analysisModel}`;
  }
  if (mode === "local") {
    return `本机 · ${settings.minutesModel || settings.analysisModel}`;
  }
  return `${providerLabel(catalog, external?.analysisProvider ?? "")} · ${settings.minutesExternalModel || external?.model || "待配置"}`;
}

function externalModelOptions(
  catalog: ProviderCatalog | null,
  external: ExternalAiSettings | null,
  current: string,
): string[] {
  const provider = catalog?.providers.find((item) => item.id === external?.analysisProvider);
  const models = provider?.analysis?.models ?? [];
  const options = new Set(models);
  if (external?.model) options.add(external.model);
  if (current) options.add(current);
  return [...options];
}

/** 卡片头的第三方六态药丸：与表单状态条同一推导函数、同一词表。 */
function ExternalVerifyPill({
  target,
  settings,
  health,
  credentialRevision,
  catalogVersion,
  fallbackState,
}: {
  target: "analysis" | "transcription";
  settings: ExternalAiSettings | null;
  health: ProviderHealthSnapshot | null;
  credentialRevision: number;
  catalogVersion: number;
  fallbackState: "unverified" | "unconfigured";
}) {
  if (!settings) return <StatusPill ok={null} />;
  const state = deriveVerifyState({
    hasCredentials: target === "analysis" ? settings.hasApiKey : settings.transcriptionHasApiKey,
    providerId: target === "analysis" ? settings.analysisProvider : settings.transcriptionProvider,
    baseUrl: target === "analysis" ? settings.baseUrl : settings.transcriptionBaseUrl,
    model: target === "analysis" ? settings.model : settings.transcriptionModel,
    health,
    credentialRevision,
    catalogVersion,
    draftDeviation: false,
    busy: false,
  });
  const description =
    state === "verified"
      ? verifiedDescription(health)
      : state === "failed"
        ? failedDescription(health)
        : null;
  // 卡片头窄：长描述只保留到冒号前。
  return (
    <VerifyStatusPill
      state={state === "unverified" ? fallbackState : state}
      description={description}
    />
  );
}

function providerLabel(catalog: ProviderCatalog | null, providerId: string): string {
  return (
    catalog?.providers.find((provider) => provider.id === providerId)?.label ??
    (providerId && providerId !== "none" ? providerId : "第三方服务")
  );
}

function preprocessorText(preprocessor: AudioPreprocessorStatus | null): string {
  if (!preprocessor) return "正在读取音频预处理状态…";
  if (!preprocessor.enhancedAvailable) return "音频预处理：FFmpeg 不可用，将使用兼容模式";
  // 后端给的 version 是 `ffmpeg -version` 的整行，里面带着版权声明；
  // 界面上只要版本号，不要那一段法律文本。
  const version = preprocessor.version?.match(/\d+\.\d+(\.\d+)?/)?.[0];
  return `音频预处理：增强模式 · FFmpeg${version ? ` ${version}` : ""}`;
}

export { formatBytes };
