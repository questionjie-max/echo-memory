/**
 * 模型选择的统一文案。
 *
 * 这里只放「为什么选它」和展示用标签，不放 URL、大小常量或安装路径——
 * 那些必须由后端状态给，避免前后端各说一套。
 */

export interface LocalModelSuggestion {
  name: string;
  /** 一行解释，显示在模型名下面。 */
  hint: string;
  /** 推荐 / 更轻 / 默认之类的短标签。 */
  badge?: string;
  /** 已知体积；不知道就不写，不编数字。 */
  sizeLabel?: string;
}

/** 转写引擎的固定说明。SenseVoice / Whisper 的安装状态仍来自后端。 */
export const ASR_COPY = {
  auto: {
    title: "自动（推荐）",
    badge: "推荐",
    hint: "中文/粤语用 SenseVoice，其他语言用 Whisper；不确定就选这个。",
  },
  sensevoice: {
    title: "SenseVoice-Small（int8）",
    badge: "中文首选",
    hint: "中文会议/课程更快，带逐字时间戳；不支持识别热词。免登录镜像下载。",
    sizeLabel: "约 239MB",
  },
  whisper: {
    title: "Whisper",
    badge: "多语言",
    hint: "多语言、词汇库热词、兼容回退；中文长录音可能产生局部幻觉。",
  },
  whisperx: {
    title: "whisperX",
    badge: "实验",
    hint: "只在需要区分说话人时用；本机运行，首次使用需额外安装并授权模型。",
  },
} as const;

/** 分析模型推荐。真实体积只有拉取时后端才拿得到，能确定才写。 */
export const ANALYSIS_MODEL_SUGGESTIONS: LocalModelSuggestion[] = [
  {
    name: "qwen2.5:7b",
    hint: "默认选择，中文分析更稳；体积约 4.7GB。",
    badge: "推荐",
    sizeLabel: "约 4.7GB",
  },
  {
    name: "qwen3.5:4b",
    hint: "更小更快，机器配置吃紧时用它；体积以拉取时为准。",
    badge: "更轻",
  },
];

/** 纪要同样是总结任务，但更看归纳能力，默认跟随分析。 */
export const MINUTES_MODEL_SUGGESTIONS: LocalModelSuggestion[] = [
  {
    name: "qwen2.5:7b",
    hint: "默认选择，中文纪要更稳；体积约 4.7GB。",
    badge: "推荐",
    sizeLabel: "约 4.7GB",
  },
  {
    name: "qwen3.5:4b",
    hint: "更小更快，机器配置吃紧时用它；体积以拉取时为准。",
    badge: "更轻",
  },
];
