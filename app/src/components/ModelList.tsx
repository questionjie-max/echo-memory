/**
 * 模型列表：设置面板与引导向导共用。
 *
 * 统一语义：未下载 → 下载中 → 已下载 → 已启用。
 * 点已下载的行就是启用；下载状态长在模型自己那一行上。
 */
import type { LocalAiStatus, LocalModelInfo, RecommendedModel } from "../shared/types";
import type { LocalModelSuggestion } from "../lib/model-catalog";
import { Button } from "./SettingsKit";
import { ModelChoiceList, type ModelChoice } from "./ModelChoiceList";
import { PlusIcon } from "./icons";
import { formatBytes, type DownloadState } from "./useModelDownloads";

export { ANALYSIS_MODEL_SUGGESTIONS } from "../lib/model-catalog";

function baseName(path: string): string {
  return path.split("/").pop() ?? path;
}

/**
 * 推荐模型在磁盘上的真实文件名。
 * 已安装模型的 id 是文件名去掉后缀（`ggml-large-v3-turbo-q5_0`），而推荐模型的 id 是
 * `large-v3-turbo-q5_0` —— 两个 id 天生对不上，所以只能比文件名。
 */
function isRecommendedModel(path: string, recommended: RecommendedModel): boolean {
  return baseName(path) === recommended.fileName;
}

/** 推荐模型始终用后端给的可读名字，其余用真实文件名 —— 和用户在磁盘上看到的一致。 */
export function whisperModelTitle(model: { id: string; path: string }, recommended: RecommendedModel): string {
  return isRecommendedModel(model.path, recommended) ? recommended.label : model.id;
}

export function WhisperModelList({
  status,
  download,
  onSelect,
  onDownload,
  onCancel,
  onChooseFile,
  selectable = true,
  disabled = false,
  disabledHint,
  hint,
}: {
  status: LocalAiStatus;
  download?: DownloadState;
  onSelect: (path: string) => void;
  onDownload: (modelId: string) => void;
  onCancel: (modelId: string) => void;
  onChooseFile?: () => void;
  selectable?: boolean;
  /** 另一个模型正在下载时，下载按钮禁用。 */
  disabled?: boolean;
  disabledHint?: string;
  hint?: string | false;
}) {
  const recommended = status.recommendedWhisperModel;
  const current = status.whisperModelPath;
  const downloaded =
    status.whisperModels.some((model) => isRecommendedModel(model.path, recommended)) ||
    download?.phase === "done";
  const running = download?.phase === "running";
  const choices: ModelChoice[] = status.whisperModels.map((model) => {
    const active = current === model.path;
    return {
      id: model.path,
      title: whisperModelTitle(model, recommended),
      hint: active && status.whisperModelSource
        ? `${status.whisperModelSource} · 多语言，支持热词`
        : "多语言，支持热词；中文长录音可能产生局部幻觉。",
      installed: true,
      active,
      sizeLabel: formatBytes(model.size),
      onActivate: selectable ? () => onSelect(model.path) : undefined,
      titleAttr: model.path,
    };
  });
  if (!status.whisperModels.some((model) => isRecommendedModel(model.path, recommended))) {
    const partial = status.pendingWhisperDownload;
    const resuming = Boolean(partial && partial.bytes > 0);
    choices.push({
      id: recommended.id,
      title: recommended.label,
      hint: running
        ? "正在下载"
        : download?.phase === "failed"
          ? "下载失败，已保留已下载的部分"
          : resuming
            ? `已下载 ${formatBytes(partial?.bytes ?? 0)}，可以接着下`
            : `应用内下载，支持断点续传 · ${formatBytes(recommended.bytes)}`,
      badge: "推荐",
      installed: downloaded,
      active: false,
      download: download?.model === recommended.id ? download : undefined,
      downloadLabel: resuming ? "继续下载" : undefined,
      sizeLabel: formatBytes(recommended.bytes),
      onDownload: () => onDownload(recommended.id),
      onCancel: () => onCancel(recommended.id),
      disabled,
      disabledHint,
    });
  }

  return (
    <>
      <ModelChoiceList choices={choices} hint={hint} ariaLabel="Whisper 模型" />
      {onChooseFile && (
        <Button variant="dashed" onClick={onChooseFile}>
          <PlusIcon size={14} /> 使用本机已有的 GGML 模型文件…
        </Button>
      )}
    </>
  );
}

/** Ollama 的嵌入模型在名字里都带 embedding/embed，用它做分析只会得到垃圾结果。 */
function isEmbeddingModel(name: string): boolean {
  return /embed/i.test(name);
}

export function OllamaModelList({
  models,
  selected,
  suggestions,
  downloads,
  onSelect,
  onDownload,
  onCancel,
  available,
  role,
  disabled = false,
  disabledHint,
  hint,
}: {
  models: LocalModelInfo[];
  selected: string;
  suggestions: LocalModelSuggestion[];
  downloads: Record<string, DownloadState>;
  onSelect: (name: string) => void;
  onDownload: (name: string) => void;
  onCancel: (name: string) => void;
  available: boolean;
  /** analysis 会把嵌入模型滤掉：它们是拿来算向量的，选来写分析只会出错。 */
  role: "analysis" | "embedding";
  disabled?: boolean;
  disabledHint?: string;
  hint?: string | false;
}) {
  /** analysis 会把嵌入模型滤掉；embedding 反过来只留嵌入模型（外加当前选中的那个，
      免得用户自定义的不带 embed 字样的模型从列表里消失）。 */
  const visible =
    role === "analysis"
      ? models.filter((model) => !isEmbeddingModel(model.name))
      : models.filter((model) => isEmbeddingModel(model.name) || model.name === selected);
  const installedNames = new Set(visible.map((model) => model.name));
  const missingSuggestions = suggestions.filter(
    (item) => !installedNames.has(item.name) && (role === "embedding" || !isEmbeddingModel(item.name)),
  );

  const choices: ModelChoice[] = visible.map((model) => {
    const active = model.name === selected;
    const download = downloads[model.name];
    return {
      id: model.name,
      title: model.name,
      hint: isEmbeddingModel(model.name)
        ? "记忆检索引擎，负责把逐字稿变成可检索的向量。"
        : "本机 Ollama 模型，逐字稿不离开设备。",
      installed: true,
      active,
      download,
      sizeLabel: formatBytes(model.size),
      onActivate: () => onSelect(model.name),
    };
  });

  for (const item of missingSuggestions) {
    const download = downloads[item.name];
    choices.push({
      id: item.name,
      title: item.name,
      hint: item.hint,
      badge: item.badge,
      sizeLabel: item.sizeLabel,
      installed: download?.phase === "done",
      active: false,
      download,
      onDownload: () => onDownload(item.name),
      onCancel: () => onCancel(item.name),
      disabled: disabled || !available,
      disabledHint: !available ? "Ollama 服务未运行" : disabledHint,
    });
  }

  return <ModelChoiceList choices={choices} hint={hint} ariaLabel="本机模型" />;
}
