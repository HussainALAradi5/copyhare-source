import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";

const core = vi.hoisted(() => ({ replies: {} as Record<string, unknown>, calls: [] as [string, unknown][], path: null as string | null }));
vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => false,
  invoke: (command: string, args: unknown) => {
    core.calls.push([command, args]);
    const reply = core.replies[command];
    return Promise.resolve(typeof reply === "function" ? (reply as (args: unknown) => unknown)(args) : reply);
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: () => Promise.resolve(core.path) }));

import { ConfirmDialog } from "../../components/common/feedback/confirm-dialog";
import { useHistoryStore } from "../../stores/history/history-store";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { TransferDetailPage } from "../transfers/transfer-detail-page";
import { HistoryPage } from "./history-page";

const item = (id: string, name: string, more = {}) => ({
  id,
  code: `TRF-${id}`,
  status: "completed",
  mode: "copy",
  sources: [{ kind: "pc", path: `D:\\Games\\${name}` }],
  destination: { kind: "device", deviceId: "d", path: "/sdcard/Library" },
  deviceName: "AYN Thor",
  sentBytes: 16_500_000_000,
  sentFiles: 48_162,
  totalBytes: 16_500_000_000,
  totalFiles: 48_162,
  skippedFiles: 0,
  failedFiles: 0,
  keptOriginals: 0,
  createdAt: new Date().toISOString(),
  finishedAt: new Date().toISOString(),
  durationMs: 738_000,
  averageSpeed: 22_000_000,
  ...more,
});
const all = [item("1", "Island"), item("2", "Photos", { status: "completedWithIssues", skippedFiles: 2 })];
const page = (items: unknown[], totalItems = items.length) => ({ items, page: 1, pageSize: 50, totalItems, totalPages: 1 });

const open = (path = "/history") =>
  render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/history" element={<HistoryPage />} />
        <Route path="/history/:id" element={<TransferDetailPage />} />
      </Routes>
      <ConfirmDialog />
    </MemoryRouter>,
  );

describe("HistoryPage", () => {
  beforeEach(() => {
    core.calls.length = 0;
    core.path = null;
    useHistoryStore.setState({ search: "", result: "all", items: [], total: 0, loaded: false, error: null });
    core.replies = {
      list_history: ({ query }: { query: { search: string; result: string } }) =>
        page(all.filter((i) => (query.result === "all" || i.status !== "completed") && i.sources[0]!.path.toLowerCase().includes(query.search))),
    };
  });

  it("lists the copies of a day with their numbers", async () => {
    open();
    const today = await screen.findByRole("region", { name: "Today" });
    expect(within(today).getByText("Island")).toBeInTheDocument();
    expect(within(today).getByText("16.5 GB · 48,162 files · 12 min · 22.0 MB/s", { selector: "li:first-child *" })).toBeInTheDocument();
    expect(within(today).getByText("2 files skipped")).toBeInTheDocument();
  });

  it("searches and filters, and says when nothing matches", async () => {
    open();
    await screen.findByText("Island");
    await userEvent.type(screen.getByRole("searchbox"), "island");
    await waitFor(() => expect(screen.queryByText("Photos")).not.toBeInTheDocument());
    await userEvent.click(screen.getByRole("button", { name: "With problems" }));
    expect(await screen.findByText("No copies match")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Clear search" }));
    expect(await screen.findByText("Photos")).toBeInTheDocument();
  });

  it("asks before it removes one or all", async () => {
    open();
    await userEvent.click(await screen.findByRole("button", { name: "Remove Island from history" }));
    const dialog = await screen.findByRole("alertdialog");
    expect(dialog).toHaveTextContent("The copied files stay where they are.");
    expect(core.calls.some(([command]) => command === "remove_from_history")).toBe(false);
    await userEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(screen.queryByText("Island")).not.toBeInTheDocument());
    expect(core.calls).toContainEqual(["remove_from_history", { id: "1" }]);
    await userEvent.click(screen.getByRole("button", { name: "Clear history" }));
    expect(await screen.findByRole("alertdialog")).toHaveTextContent("not only the ones shown now");
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(core.calls.some(([command]) => command === "clear_history")).toBe(false);
  });

  it("goes on after a removal without missing a copy", async () => {
    const many = Array.from({ length: 60 }, (_, i) => item(String(i), `Folder ${i}`));
    let left = many;
    core.replies.list_history = ({ query }: { query: { page: number } }) => page(left.slice((query.page - 1) * 50, query.page * 50), left.length);
    core.replies.remove_from_history = ({ id }: { id: string }) => void (left = left.filter((i) => i.id !== id));
    open();
    await userEvent.click(await screen.findByRole("button", { name: "Remove Folder 3 from history" }));
    await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Remove" }));
    await screen.findByText("49 of 59 copies");
    await userEvent.click(screen.getByRole("button", { name: "Show more" }));
    await screen.findByText("50 of 59 copies");
    await userEvent.click(screen.getByRole("button", { name: "Show more" }));
    expect(await screen.findByText("59 copies")).toBeInTheDocument();
    expect(screen.getAllByRole("listitem")).toHaveLength(59);
  });

  it("opens a copy with its graph, its limit, and its report, and copies it again", async () => {
    const samples = [1, 2, 3, 4].map((second) => ({ second, bytesPerSecond: second * 10_000_000, filesPerSecond: 5, bottleneck: "deviceStorage" }));
    core.replies.get_transfer = {
      job: { ...all[0], alreadyThereFiles: 0, leftOut: ["Island/dlc"] },
      samples: [],
      report: { mode: "copy", sentFiles: 48_162, sentBytes: 16_500_000_000, alreadyThereFiles: 0, durationMs: 10_000, averageSpeed: 22_000_000, peakSpeed: 40_000_000, filesPerSecond: 65.2, bottleneck: "deviceStorage", limits: { link: 1_800, deviceStorage: 8_200, pcReads: 0, pcWrites: 0 }, resumes: 1, verifyMode: "size", issues: [], moreIssues: 0, speedSamples: samples },
    };
    core.path = "D:\\Reports\\island.JSON";
    open();
    await userEvent.click(await screen.findByText("Island"));
    expect(await screen.findByText("The storage of AYN Thor was the limit for 82% of the time.")).toBeInTheDocument();
    expect(screen.getByText("You left out").nextElementSibling).toHaveTextContent("Island/dlc");
    const graph = screen.getByRole("slider");
    graph.focus();
    await userEvent.keyboard("{Home}");
    expect(graph).toHaveAttribute("aria-valuetext", "1 s · 10.0 MB/s · 5 files a second · limit: the storage of AYN Thor");
    await userEvent.click(screen.getByRole("button", { name: "Save report" }));
    await waitFor(() => expect(core.calls).toContainEqual(["save_report_file", { id: "1", format: "json", path: "D:\\Reports\\island.JSON" }]));
    await userEvent.click(screen.getByRole("button", { name: "Copy again" }));
    expect(useTransfersStore.getState().sheet).toEqual({ sources: all[0]!.sources, destination: all[0]!.destination, mode: "copy" });
    await userEvent.click(screen.getByRole("button", { name: "History" }));
    expect(await screen.findByRole("searchbox")).toBeInTheDocument();
  });
});
