/**
 * 纪要模型：跟随分析 / 本机指定 / 第三方指定（复用分析账号）。
 */
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import SettingsPanel from "../../src/components/SettingsPanel";
import * as tauri from "../../src/lib/tauri";
import {
  externalAiSettingsFixture,
  localAiStatusFixture,
  setupSettingsMocks,
} from "./settings-mocks";

const listeners = vi.hoisted(() => ({
  handlers: {} as Record<string, (event: { payload: unknown }) => void>,
}));

vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, handler: (event: { payload: unknown }) => void) => {
    listeners.handlers[name] = handler;
    return Promise.resolve(() => undefined);
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: () => Promise.resolve(null) }));
vi.mock("../../src/lib/tauri");

async function renderPanel() {
  render(<SettingsPanel open onClose={() => undefined} />);
  await screen.findByText("AI 模型", { selector: "button" });
  await screen.findByText("转写", { selector: "h3" });
}

function card(title: string): HTMLElement {
  return screen.getByText(title, { selector: "h3" }).closest("section") as HTMLElement;
}

beforeEach(() => {
  vi.resetAllMocks();
  listeners.handlers = {};
  setupSettingsMocks(tauri);
});

describe("AI 模型：纪要来源", () => {
  it("默认为跟随分析，并显示当前实际使用的分析模型", async () => {
    vi.mocked(tauri.getLocalAiStatus).mockResolvedValue(
      localAiStatusFixture({
        ollamaModels: [{ name: "qwen2.5:7b", size: 4_683_073_536 }],
      }),
    );
    await renderPanel();

    const minutes = card("纪要");
    // 「跟随分析」既是分段按钮也是当前行标题，两处都应在。
    expect(within(minutes).getAllByText("跟随分析").length).toBeGreaterThanOrEqual(2);
    expect(within(minutes).getByText("已启用")).toBeTruthy();
    expect(within(minutes).getByText(/当前使用本机 Ollama · qwen2.5:7b/)).toBeTruthy();
  });

  it("切到本机时写入本机模型，并保留可回退的分析模型", async () => {
    vi.mocked(tauri.getLocalAiStatus).mockResolvedValue(
      localAiStatusFixture({
        ollamaModels: [{ name: "qwen2.5:7b", size: 4_683_073_536 }],
      }),
    );
    await renderPanel();

    fireEvent.click(within(card("纪要")).getByRole("button", { name: "本机" }));
    await waitFor(() =>
      expect(tauri.updateKnowledgeSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          minutesMode: "local",
          minutesModel: "qwen2.5:7b",
        }),
      ),
    );
  });

  it("已单独指定本机模型时，该行显示为已启用", async () => {
    vi.mocked(tauri.getLocalAiStatus).mockResolvedValue(
      localAiStatusFixture({
        ollamaModels: [
          { name: "qwen2.5:7b", size: 4_683_073_536 },
          { name: "qwen3.5:4b", size: 2_500_000_000 },
        ],
        settings: {
          transcriptionLanguage: "zh",
          whisperModelPath: "",
          analysisModel: "qwen2.5:7b",
          embeddingModel: "qwen3-embedding:0.6b",
          minutesMode: "local",
          minutesModel: "qwen3.5:4b",
          minutesExternalModel: "",
        },
      }),
    );
    await renderPanel();

    const minutes = card("纪要");
    const row = within(minutes).getByText("qwen3.5:4b").closest(".em-row") as HTMLElement;
    expect(within(row).getByText("已启用")).toBeTruthy();
  });

  it("第三方账号未配置时给出提示，不假装已启用", async () => {
    vi.mocked(tauri.getLocalAiStatus).mockResolvedValue(
      localAiStatusFixture({
        settings: {
          transcriptionLanguage: "zh",
          whisperModelPath: "",
          analysisModel: "qwen2.5:7b",
          embeddingModel: "qwen3-embedding:0.6b",
          minutesMode: "external",
          minutesModel: "",
          minutesExternalModel: "",
        },
      }),
    );
    vi.mocked(tauri.getExternalAiSettings).mockResolvedValue(
      externalAiSettingsFixture({ hasApiKey: false, privacyConsentAt: null }),
    );
    await renderPanel();

    const minutes = card("纪要");
    expect(within(minutes).getByText("未配置")).toBeTruthy();
    expect(within(minutes).getByText(/还没有可用的云端文本账号/)).toBeTruthy();
  });

  it("第三方账号已配置时可用同一账号单独选纪要模型（分析仍可留在本机）", async () => {
    vi.mocked(tauri.getLocalAiStatus).mockResolvedValue(
      localAiStatusFixture({
        settings: {
          transcriptionLanguage: "zh",
          whisperModelPath: "",
          analysisModel: "qwen2.5:7b",
          embeddingModel: "qwen3-embedding:0.6b",
          minutesMode: "external",
          minutesModel: "",
          minutesExternalModel: "gpt-4.1-mini",
        },
      }),
    );
    vi.mocked(tauri.getExternalAiSettings).mockResolvedValue(
      externalAiSettingsFixture({
        enabled: false,
        hasApiKey: true,
        privacyConsentAt: "2026-12-01T00:00:00Z",
        model: "gpt-4.1-mini",
      }),
    );
    await renderPanel();

    const minutes = card("纪要");
    expect(within(minutes).getByText(/使用 OpenAI 的账号与 Key/)).toBeTruthy();
    const select = within(minutes).getByLabelText("纪要模型") as HTMLSelectElement;
    expect(select.value).toBe("gpt-4.1-mini");

    fireEvent.change(select, { target: { value: "gpt-4o-mini" } });
    await waitFor(() =>
      expect(tauri.updateKnowledgeSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          minutesMode: "external",
          minutesExternalModel: "gpt-4o-mini",
        }),
      ),
    );
  });
});
