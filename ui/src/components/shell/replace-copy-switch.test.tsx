import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => false, invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

import { useShellStore } from "../../stores/shell/shell-store";
import { ReplaceCopyQuestion } from "./replace-copy-question";
import { ReplaceCopySwitch } from "./replace-copy-switch";

describe("Replace Windows copy", () => {
  beforeEach(() => act(() => useShellStore.setState({ explorerPaste: "notAsked", explorerPasteError: null, changing: false })));

  it("asks once, and the answer turns the switch on", async () => {
    invoke.mockResolvedValue({ state: "on" });
    render(<><ReplaceCopySwitch /><ReplaceCopyQuestion /></>);
    expect(screen.getByRole("switch", { name: "Replace Windows copy" })).not.toBeChecked();
    await userEvent.click(screen.getByRole("button", { name: "Use CopyHare" }));
    expect(invoke).toHaveBeenCalledWith("set_explorer_paste", { on: true });
    expect(screen.getByRole("switch")).toBeChecked();
  });

  it("is off and says why when Ctrl+V was taken at start", async () => {
    invoke.mockResolvedValue({ state: "off", errorCode: "EXPLORER_WATCH_FAILED" });
    render(<ReplaceCopySwitch />);
    const stop = useShellStore.getState().start();
    await vi.waitFor(() => expect(screen.getByRole("switch")).toHaveAttribute("title", expect.stringContaining("Another program may use Ctrl+V")));
    expect(screen.getByRole("switch")).not.toBeChecked();
    stop();
  });

  it("stays as it was when the core refuses", async () => {
    invoke.mockRejectedValue({ code: "EXPLORER_WATCH_FAILED", message: "taken" });
    render(<ReplaceCopySwitch />);
    await userEvent.click(screen.getByRole("switch"));
    expect(screen.getByRole("switch")).not.toBeChecked();
    expect(screen.getByRole("switch")).toBeEnabled();
  });
});
