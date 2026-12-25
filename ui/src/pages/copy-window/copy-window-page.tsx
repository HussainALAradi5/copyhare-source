import clsx from "clsx";
import { useCallback, useEffect, useRef, useState } from "react";
import { LiveAnnouncer } from "../../components/common/a11y/live-announcer";
import { CopyDeck } from "../../components/copy-window/copy-deck";
import { OneCopy } from "../../components/copy-window/one-copy";
import { usePixelRatio } from "../../hooks/copy-window/use-pixel-ratio";
import { usePastes } from "../../hooks/copy-window/use-pastes";
import { copyViewChoice, textSizeChoice, type CopyWindowView } from "../../services/settings/display-settings";
import { shellService } from "../../services/shell/shell-service";
import "../../styles/copy-window.css";

/** Every paste: alone it has the whole window, several get a lane each (copyhare-docs: ui/pages/copy-window/copy-window.md). */
export function CopyWindowPage() {
  const { ids, leave } = usePastes();
  const chosen = copyViewChoice.use();
  /** The view switched to in this window; a new choice in Settings wins over it. */
  const [switched, setSwitched] = useState<{ from: CopyWindowView; detailed: boolean } | null>(null);
  const detailed = switched?.from === chosen ? switched.detailed : chosen === "large";
  const pixelRatio = usePixelRatio();
  const [asleep, setAsleep] = useState(document.hidden);
  /** The lane whose details are open, and how many copies there were then: a new one brings the lanes back. */
  const [opened, setOpened] = useState<{ id: string; count: number } | null>(null);
  const colors = useRef(new Map<string, number>());
  const colorIndex = useCallback((id: string) => {
    const known = colors.current;
    if (!known.has(id)) known.set(id, known.size);
    return known.get(id)!;
  }, []);

  useEffect(() => {
    const changed = () => setAsleep(document.hidden);
    document.addEventListener("visibilitychange", changed);
    return () => document.removeEventListener("visibilitychange", changed);
  }, []);

  const count = ids?.length ?? 0;
  const single = count === 1 ? ids![0] : opened && opened.count >= count && ids?.includes(opened.id) ? opened.id : undefined;
  const large = single !== undefined && (detailed || count > 1);
  // The window opens small for the screen it is on, so the first small view at the normal text size needs no size.
  const sized = useRef(textSizeChoice.get() === textSizeChoice.standard ? `small ${pixelRatio}` : "");
  useEffect(() => {
    if (count === 0) return;
    const view = single === undefined ? "lanes" : large ? "large" : "small";
    const size = `${view} ${pixelRatio}`;
    if (size === sized.current) return;
    sized.current = size;
    // The lanes set their own height.
    if (view !== "lanes") void shellService.resizeCopyWindow(view === "large", pixelRatio).catch(() => undefined);
  }, [count, single, large, pixelRatio]);

  const switchView = () => setSwitched({ from: chosen, detailed: !detailed });

  return (
    <main aria-label="Copying" className={clsx("h-full bg-surface px-4 pb-3.5 pt-1.5", asleep && "cw-asleep")}>
      {single !== undefined ? (
        <OneCopy
          key={single}
          pasteId={single}
          detailed={large}
          onLeave={() => leave(single)}
          onSwitchView={switchView}
          onBack={count > 1 ? () => setOpened(null) : undefined}
        />
      ) : count > 1 ? (
        <CopyDeck ids={ids!} colorIndex={colorIndex} onLeave={leave} onOpen={(id) => setOpened({ id, count })} />
      ) : (
        <p role="status" className="grid h-full place-items-center" data-tauri-drag-region>Getting ready</p>
      )}
      <LiveAnnouncer />
    </main>
  );
}
