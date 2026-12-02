/**
 * 统一模型行：未下载 → 下载中 → 已下载 → 已启用。
 *
 * 一张列表只允许一个「已启用」；点已下载的行就是打勾启用，
 * 不再区分「引擎」和「模型文件」两层选择器。
 */
import type { ReactNode } from "react";
import { Button, List, ListRow, Pill, Progress, type RowState } from "./SettingsKit";
import { formatBytes, type DownloadState } from "./useModelDownloads";

export interface ModelChoice {
  id: string;
  title: string;
  /** 为什么选它；显示在标题下面。 */
  hint?: string;
  /** 推荐 / 更轻 / 中文首选等短标签。 */
  badge?: string;
  /** 已安装后的体积文案，如「约 4.7GB」或真实字节数。 */
  sizeLabel?: string;
  installed: boolean;
  active: boolean;
  /** 策略/能力行（如「自动」「whisperX」）没有模型文件下载，不显示「已下载」。 */
  hideDownloadedBadge?: boolean;
  download?: DownloadState;
  /** 下载按钮文案覆盖，如「继续下载」。 */
  downloadLabel?: string;
  onDownload?: () => void;
  onCancel?: () => void;
  /** 点已下载行时调用；未安装或已启用时不会触发。 */
  onActivate?: () => void;
  /** 未安装但不需要下载时的按钮，如 whisperX 的安装说明。 */
  actionLabel?: string;
  onAction?: () => void;
  /** 禁用的下载/操作按钮。 */
  disabled?: boolean;
  disabledHint?: string;
  /** 额外一行说明，如「自动模式下中文会用它」。 */
  note?: string;
  titleAttr?: string;
  /** 自定义尾部署（如「使用本机文件…」），有值时覆盖默认尾部。 */
  trail?: ReactNode;
}

export function ModelChoiceList({
  choices,
  hint = "点已下载的模型即可启用，同一时间只启用一个。",
  ariaLabel,
}: {
  choices: ModelChoice[];
  hint?: string | false;
  ariaLabel?: string;
}) {
  return (
    <div className="em-model-choice" aria-label={ariaLabel}>
      {hint !== false && <p className="em-hint">{hint}</p>}
      <List>
        {choices.map((choice) => (
          <ModelChoiceRow key={choice.id} choice={choice} />
        ))}
      </List>
    </div>
  );
}

function ModelChoiceRow({ choice }: { choice: ModelChoice }) {
  const running = choice.download?.phase === "running";
  const failed = choice.download?.phase === "failed";
  const state: RowState = choice.active
    ? "done"
    : running
      ? "working"
      : failed
        ? "error"
        : "idle";

  const canActivate = choice.installed && !choice.active && !running && Boolean(choice.onActivate);
  const meta = failed
    ? "下载失败，已保留已下载的部分"
    : running
      ? choice.download?.total
        ? `${formatBytes(choice.download.completed ?? 0)} / ${formatBytes(choice.download.total)}`
        : (choice.download?.label ?? "正在准备下载")
      : [choice.hint, choice.note].filter(Boolean).join(" · ");

  return (
    <div>
      <ListRow
        state={state}
        title={choice.title}
        titleAttr={choice.titleAttr}
        selected={choice.active}
        badge={
          <>
            {choice.badge && <Pill>{choice.badge}</Pill>}
            {choice.active ? (
              <Pill tone="accent">已启用</Pill>
            ) : choice.installed && !choice.hideDownloadedBadge ? (
              <Pill>已下载</Pill>
            ) : null}
          </>
        }
        meta={meta || undefined}
        trail={
          choice.trail ??
          renderTrail(choice, { running, failed })
        }
        onSelect={canActivate ? choice.onActivate : undefined}
      />
      {running && (
        <Progress
          completed={choice.download?.completed ?? null}
          total={choice.download?.total ?? null}
          label={choice.download?.label ?? "正在下载"}
        />
      )}
      {failed && choice.download?.error && (
        <p className="em-hint" role="alert">
          {choice.download.error}
        </p>
      )}
    </div>
  );
}

function renderTrail(
  choice: ModelChoice,
  state: { running: boolean; failed: boolean },
): ReactNode {
  if (state.running) {
    return (
      <Button
        variant="quiet"
        ariaLabel={`取消下载 ${choice.title}`}
        onClick={choice.onCancel}
      >
        取消
      </Button>
    );
  }
  if (!choice.installed && choice.onDownload) {
    const label = state.failed ? "重试" : (choice.downloadLabel ?? "下载");
    return (
      <>
        {choice.sizeLabel && <span>{choice.sizeLabel}</span>}
        <Button
          variant="primary"
          ariaLabel={`${label} ${choice.title}`}
          disabled={choice.disabled}
          title={choice.disabled ? choice.disabledHint : undefined}
          onClick={choice.onDownload}
        >
          {label}
        </Button>
      </>
    );
  }
  if (!choice.installed && choice.onAction && choice.actionLabel) {
    return (
      <Button variant="ghost" onClick={choice.onAction} disabled={choice.disabled}>
        {choice.actionLabel}
      </Button>
    );
  }
  if (choice.installed && choice.sizeLabel) {
    return choice.sizeLabel;
  }
  return null;
}

/** 把真实字节转成列表里习惯的短标签。 */
export function sizeLabel(bytes: number | null | undefined): string | undefined {
  return bytes && bytes > 0 ? formatBytes(bytes) : undefined;
}
