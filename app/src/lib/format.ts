/**
 * 跨组件共享的展示格式化工具。
 * 时间格式统一为 `分:秒`（如 3:07）；超过 1 小时由调用方自行拼装日期文案。
 */
import type { RecordStatus } from "../shared/types";

/**
 * 将毫秒格式化为 `分:秒`。
 * @param round 为 true 时秒数四舍五入（录音时长展示），默认向下取整（时间点定位）。
 */
export function formatMinutesSeconds(ms: number, round = false): string {
  const totalSeconds = round ? Math.round(ms / 1000) : Math.floor(ms / 1000);
  return `${Math.floor(totalSeconds / 60)}:${String(totalSeconds % 60).padStart(2, "0")}`;
}

/** 记录是否处于本机处理中（准备/转写/分析/等待重试/取消中），用于轮询与状态徽标。 */
export function isProcessingStatus(status: RecordStatus): boolean {
  return (
    status === "preparing" ||
    status === "transcribing" ||
    status === "analyzing" ||
    status === "waiting_retry" ||
    status === "cancelling"
  );
}

/** 体量文案（与后端 human_bytes 同口径），用于磁盘空间提醒。 */
export function formatBytes(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${bytes} B` : `${value.toFixed(1)} ${units[unit]}`;
}
