import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { BookmarkDto } from "../../interfaces/dtos/browse/browse-dtos";
import { BookmarkList } from "./bookmark-list";
import { Breadcrumb } from "./breadcrumb";
import { FilePane } from "./file-pane";

const part = (label: string, path: string) => ({ label, location: { kind: "device" as const, deviceId: "d1", path } });

describe("Breadcrumb", () => {
  it("collapses the middle and marks the current folder", async () => {
    const onNavigate = vi.fn();
    const parts = [
      part("Internal storage", "/sdcard"),
      part("Library", "/sdcard/Library"),
      part("switch", "/sdcard/Library/games"),
      part("game", "/sdcard/Library/games/game"),
      part("Terrain", "/sdcard/Library/games/game/Terrain"),
    ];
    render(<Breadcrumb pane="Left pane" parts={parts} onNavigate={onNavigate} editing={false} onEditDone={() => {}} currentPath="/x" />);
    expect(screen.getByText("…")).toBeInTheDocument();
    expect(screen.queryByText("Library")).not.toBeInTheDocument();
    expect(screen.getByText("Terrain")).toHaveAttribute("aria-current", "page");
    await userEvent.click(screen.getByRole("button", { name: "game" }));
    expect(onNavigate).toHaveBeenCalledWith(parts[3]!.location);
  });
});

describe("FilePane", () => {
  // jsdom has no ResizeObserver or scrollTo.
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  Element.prototype.scrollTo = () => {};
  const entry = { name: "Island", path: "D:\\Island", isFolder: true, sizeBytes: 0, isHidden: false };
  const show = (paths: string[], onCopy: () => void) => {
    const location = { kind: "pc" as const, path: "D:\\" };
    const pane = {
      source: { kind: "pc" },
      location,
      roots: [],
      listing: { location, entries: [entry], isRestricted: false },
      selection: { paths, anchor: 0 },
      focus: 0,
    } as unknown as Parameters<typeof FilePane>[0]["pane"];
    const none = () => {};
    render(
      <FilePane
        name="Left pane"
        pane={pane}
        devices={[]}
        isActive
        onActivate={none}
        showHidden={false}
        onToggleHidden={none}
        onNewFolder={none}
        onRename={() => Promise.resolve(null)}
        onDelete={none}
        onBookmark={none}
        onCopy={onCopy}
        onCopyToClipboard={vi.fn()}
        onPaste={vi.fn()}
      />,
    );
    return screen.getByRole("button", { name: "Copy to the other pane (F5)" });
  };

  it("copies the selection with the Copy button", async () => {
    const onCopy = vi.fn();
    await userEvent.click(show([entry.path], onCopy));
    expect(onCopy).toHaveBeenCalledWith([entry]);
  });

  it("disables Copy when nothing is selected", () => {
    expect(show([], () => {})).toBeDisabled();
  });
});

describe("BookmarkList", () => {
  const bookmark = (id: string, label: string, isAvailable: boolean): BookmarkDto => ({
    id,
    label,
    isAvailable,
    order: 0,
    location: { kind: "device", deviceId: "d1", path: `/sdcard/${label}` },
  });

  it("dims unavailable bookmarks and reorders with Alt+arrows", async () => {
    const onMove = vi.fn();
    const onOpen = vi.fn();
    render(
      <BookmarkList
        bookmarks={[bookmark("a", "Library", true), bookmark("b", "Music", false)]}
        onOpen={onOpen}
        onRename={() => {}}
        onRemove={() => {}}
        onMove={onMove}
      />,
    );
    expect(screen.getByText("Device not connected")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Music/ })).toBeDisabled();
    const library = screen.getByRole("button", { name: /^Library/ });
    await userEvent.click(library);
    expect(onOpen).toHaveBeenCalledOnce();
    await userEvent.keyboard("{Alt>}{ArrowDown}{/Alt}");
    expect(onMove).toHaveBeenCalledWith(expect.objectContaining({ id: "a" }), 1);
  });

  it("says how to add the first bookmark", () => {
    render(<BookmarkList bookmarks={[]} onOpen={() => {}} onRename={() => {}} onRemove={() => {}} onMove={() => {}} />);
    expect(screen.getByText(/Ctrl\+D/)).toBeInTheDocument();
  });
});
