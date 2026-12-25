import { useEffect, useState } from "react";
import { BookmarkList } from "../../components/browse/bookmark-list";
import { FilePane } from "../../components/browse/file-pane";
import { NameDialog } from "../../components/browse/name-dialog";
import { useBrowser } from "../../hooks/browse/use-browser";
import { useFilePane, type FilePaneState, type PaneSource } from "../../hooks/browse/use-file-pane";
import type { BookmarkDto, FileEntryDto } from "../../interfaces/dtos/browse/browse-dtos";
import { useShellStore } from "../../stores/shell/shell-store";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { useDevicesStore } from "../../stores/devices/devices-store";

/** The PC on the left and the first ready Android device (or the PC again) on the right. */
function initialRight(devices: ReturnType<typeof useDevicesStore.getState>["devices"]): PaneSource {
  const android = devices.find((d) => d.kind === "androidDevice" && (d.state === "connected" || d.state === "busy"));
  return android ? { kind: "device", deviceId: android.id } : { kind: "pc" };
}

export function BrowserPage() {
  const devices = useDevicesStore((s) => s.devices);
  const [showHidden, setShowHidden] = useState(false);
  const [active, setActive] = useState<0 | 1>(0);
  const left = useFilePane({ kind: "pc" }, showHidden, "Left pane");
  const right = useFilePane(initialRight(useDevicesStore.getState().devices), showHidden, "Right pane");
  const browser = useBrowser();
  const [renamingBookmark, setRenamingBookmark] = useState<BookmarkDto | null>(null);
  const panes: [FilePaneState, FilePaneState] = [left, right];

  const openBookmark = (item: BookmarkDto) => {
    const pane = panes[active];
    const source: PaneSource =
      item.location.kind === "device" && item.location.deviceId ? { kind: "device", deviceId: item.location.deviceId } : { kind: "pc" };
    const same =
      source.kind === pane.source.kind && (source.kind === "pc" || (pane.source.kind === "device" && pane.source.deviceId === source.deviceId));
    if (same) pane.open(item.location);
    else pane.setSource(source, item.location);
  };

  // The device folder on screen is the first choice when files are dropped on the window.
  const setOpenFolder = useShellStore((s) => s.setOpenFolder);
  const shown = [panes[active], ...panes].find((pane) => pane.location?.kind === "device")?.location ?? null;
  useEffect(() => {
    setOpenFolder(shown);
    return () => setOpenFolder(null);
  }, [shown, setOpenFolder]);

  const openSheet = useTransfersStore((s) => s.openSheet);
  /** F5: the selection in the active pane goes to the other pane's folder, through the new transfer sheet. */
  const copy = (entries: FileEntryDto[]) => {
    const from = panes[active].location;
    const to = panes[active === 0 ? 1 : 0].location;
    if (!from) return;
    openSheet({
      sources: entries.map((entry) => ({ kind: from.kind, deviceId: from.deviceId, path: entry.path })),
      destination: to ?? undefined,
    });
  };

  return (
    <div
      className="flex h-[calc(100vh-128px)] min-h-[460px] gap-4 max-[700px]:h-auto max-[700px]:flex-col"
      onKeyDown={(event) => {
        if ((event.ctrlKey || event.metaKey) && (event.key === "ArrowLeft" || event.key === "ArrowRight")) {
          event.preventDefault();
          const next = event.key === "ArrowLeft" ? 0 : 1;
          setActive(next);
          document.querySelectorAll<HTMLElement>('[role="grid"]')[next]?.focus();
        }
      }}
    >
      <h1 className="sr-only">Browse</h1>
      <aside aria-label="Bookmarks" className="flex w-40 shrink-0 flex-col gap-2 max-[700px]:w-full">
        <h2 className="eyebrow px-2">Bookmarks</h2>
        <BookmarkList
          bookmarks={browser.bookmarks}
          onOpen={openBookmark}
          onRename={setRenamingBookmark}
          onRemove={(b) => void browser.removeBookmark(b)}
          onMove={(b, by) => void browser.moveBookmark(b, by)}
        />
      </aside>
      {panes.map((pane, index) => (
        <FilePane
          key={index}
          name={index === 0 ? "Left pane" : "Right pane"}
          pane={pane}
          devices={devices}
          isActive={active === index}
          onActivate={() => setActive(index as 0 | 1)}
          showHidden={showHidden}
          onToggleHidden={() => {
            const next = !showHidden;
            setShowHidden(next);
            left.setShowHidden(next);
            right.setShowHidden(next);
          }}
          onNewFolder={() => browser.setNaming({ pane })}
          onRename={(entry, name) => browser.rename(pane, entry, name)}
          onDelete={(entries) => void browser.remove(pane, entries)}
          onBookmark={() => void browser.bookmark(pane)}
          onCopy={copy}
          onCopyToClipboard={(entries) => void browser.copyToClipboard(pane, entries)}
          onPaste={() => void browser.paste(pane)}
        />
      ))}
      <NameDialog
        open={browser.naming !== null}
        title="New folder"
        onSubmit={(name) => (browser.naming ? browser.createFolder(browser.naming.pane, name) : Promise.resolve(null))}
        onClose={() => browser.setNaming(null)}
      />
      <NameDialog
        open={renamingBookmark !== null}
        title="Rename bookmark"
        initialName={renamingBookmark?.label}
        submitLabel="Save"
        onSubmit={(label) => (renamingBookmark ? browser.renameBookmark(renamingBookmark, label) : Promise.resolve(null))}
        onClose={() => setRenamingBookmark(null)}
      />
    </div>
  );
}
