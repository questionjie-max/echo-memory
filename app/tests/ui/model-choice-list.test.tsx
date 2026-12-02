/**
 * 统一模型行的四态：未下载 / 下载中 / 已下载 / 已启用。
 *
 * 这里只测组件契约，不碰设置页业务；业务映射在 ai-model-settings 里测。
 */
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { ModelChoiceList, type ModelChoice } from "../../src/components/ModelChoiceList";

function choice(overrides: Partial<ModelChoice>): ModelChoice {
  return {
    id: "model-a",
    title: "模型 A",
    installed: false,
    active: false,
    ...overrides,
  };
}

describe("ModelChoiceList", () => {
  it("只给已启用的行打勾，已下载未启用显示「已下载」并可点行启用", () => {
    const onActivate = vi.fn();
    render(
      <ModelChoiceList
        choices={[
          choice({ id: "a", title: "模型 A", installed: true, active: true }),
          choice({
            id: "b",
            title: "模型 B",
            installed: true,
            onActivate,
          }),
        ]}
      />,
    );

    expect(screen.getByText("已启用")).toBeTruthy();
    expect(screen.getByText("已下载")).toBeTruthy();
    expect(screen.getByText("模型 A").closest("button")).toBeNull();

    fireEvent.click(screen.getByText("模型 B"));
    expect(onActivate).toHaveBeenCalledTimes(1);
  });

  it("未下载行给体积和下载按钮，点击触发下载", () => {
    const onDownload = vi.fn();
    render(
      <ModelChoiceList
        choices={[
          choice({
            id: "big",
            title: "大模型",
            sizeLabel: "547MB",
            onDownload,
          }),
        ]}
      />,
    );

    expect(screen.getByText("547MB")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "下载 大模型" }));
    expect(onDownload).toHaveBeenCalledTimes(1);
  });

  it("下载中显示真实字节数和百分比，取消按钮仍可用", () => {
    const onCancel = vi.fn();
    render(
      <ModelChoiceList
        choices={[
          choice({
            id: "big",
            title: "大模型",
            download: {
              model: "big",
              phase: "running",
              label: "正在下载",
              completed: 50,
              total: 100,
              error: null,
            },
            onCancel,
          }),
        ]}
      />,
    );

    expect(screen.getByText("50B / 100B")).toBeTruthy();
    expect(screen.getByText("50%")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "取消下载 大模型" }));
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("下载失败给重试和完整错误，不吞掉原因", () => {
    const onDownload = vi.fn();
    render(
      <ModelChoiceList
        choices={[
          choice({
            id: "big",
            title: "大模型",
            download: {
              model: "big",
              phase: "failed",
              label: "下载失败",
              completed: 10,
              total: 100,
              error: "连接超时",
            },
            onDownload,
          }),
        ]}
      />,
    );

    expect(screen.getByRole("alert").textContent).toContain("连接超时");
    fireEvent.click(screen.getByRole("button", { name: "重试 大模型" }));
    expect(onDownload).toHaveBeenCalledTimes(1);
  });
});
