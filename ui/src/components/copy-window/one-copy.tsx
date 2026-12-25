import clsx from "clsx";
import { useEffect } from "react";
import { useSpaceKey } from "../../hooks/common/use-space-key";
import { useCopy } from "../../hooks/copy-window/use-copy";
import { useHovered } from "../../hooks/copy-window/use-hovered";
import { useTaskbarProgress } from "../../hooks/copy-window/use-taskbar-progress";
import { isFromDevice } from "../../utilities/transfers/ends";
import { baseName } from "../../utilities/transfers/transfer-words";
import { Button } from "../common/button/button";
import { AppIcon } from "../common/icon/app-icon";
import { LimitMenu } from "../transfers/limit-menu";
import { SpeedBadges } from "../transfers/speed-badges";
import { CopyBar } from "./copy-bar";
import { CopyButtons } from "./copy-buttons";
import { DetailedView } from "./detailed-view";
import { DeviceArt } from "./device-art";
import { SpeedCritter } from "./speed-critter";
import { WindowButton } from "./window-button";
import { WindowHeader } from "./window-header";

export interface OneCopyProps {
  pasteId: string;
  detailed: boolean;
  onLeave: () => void;
  onSwitchView: () => void;
  /** Back to the lanes, when it is one of several. */
  onBack?: () => void;
}

/** One paste, small or detailed: what goes where, how far, how fast. */
export function OneCopy({ pasteId, detailed, onLeave, onSwitchView, onBack }: OneCopyProps) {
  const [hovered, hover] = useHovered();
  const copy = useCopy(pasteId, { onLeave, hovered });
  const { paste, job, progress, report, error, view, words, question, asking, setAsking, running, cancel, name } = copy;
  const phase = view?.phase;
  useTaskbarProgress(view?.done ?? 0, running, phase === "running" || phase === "preparing");

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (asking) setAsking(null);
      else if (onBack) onBack();
      else if (running) cancel();
      else onLeave();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [asking, setAsking, running, cancel, onBack, onLeave]);
  useSpaceKey(asking ? undefined : phase === "paused" ? copy.resume : view?.pause === "pause" ? () => copy.pause(false) : undefined);

  if (!paste || !view) {
    return (
      <div className="flex h-full items-center justify-between gap-4 p-1" data-tauri-drag-region>
        <p role="status">{error ? "This copy is no longer here. See Transfers in CopyHare." : "Getting ready"}</p>
        {error && <Button className="h-8! px-3.5!" onClick={onLeave}>Close</Button>}
      </div>
    );
  }

  const device = paste.deviceName;
  const fromDevice = isFromDevice(paste.sources);
  const offline = phase === "waiting";
  // Going first means something only among several.
  const badges = running && job && <SpeedBadges first={job.goesFirst && onBack !== undefined} limit={job.speedLimit} />;
  const badge = (
    <span
      className={clsx(
        "flex shrink-0 items-center gap-1.5 rounded-full border py-0.5 pl-1.5 pr-3 font-semibold transition-colors",
        offline ? "max-w-[260px] border-dashed border-error text-error" : "max-w-[190px] border-copy-teal/50 bg-copy-teal/15 text-teal-text",
      )}
    >
      <DeviceArt name={device} media={paste.driveMedia} />
      <span className={clsx("truncate", !offline && "text-text")}>{offline ? `${device} · unplugged` : device}</span>
    </span>
  );

  return (
    <div {...hover} className="flex h-full flex-col">
      <WindowHeader
        running={running}
        start={onBack && <WindowButton icon="back" label="All copies" onClick={onBack} />}
        tools={
          <>
            {detailed && badges}
            {running && job && <LimitMenu name={name} limit={job.speedLimit} onLimit={copy.setLimit} />}
          </>
        }
        extra={!onBack && <WindowButton icon={detailed ? "shrink" : "maximize"} label={detailed ? "Show less" : "Show more"} onClick={onSwitchView} />}
      >
        {view.verb} <b className="text-teal-text">{device}</b>
      </WindowHeader>

      {detailed ? (
        <DetailedView paste={paste} view={view} words={words} asking={question !== null} job={job} progress={progress} report={report} samples={copy.samples} />
      ) : (
        <>
          <p className="flex h-8 shrink-0 items-center gap-2 whitespace-nowrap">
            {fromDevice && badge}
            <AppIcon name={paste.mode === "move" ? "cut" : "folder"} size={16} className="shrink-0 text-warning" />
            <span className="max-w-[150px] shrink-0 truncate font-medium" title={paste.sources.map((s) => s.path).join("\n")}>
              {name}
            </span>
            <span aria-label="to" className="text-muted">→</span>
            {!fromDevice && badge}
            <span className="min-w-0 truncate text-[12px] text-muted" title={paste.destination.path}>
              {offline ? baseName(paste.destination.path) : paste.destination.path}
            </span>
          </p>

          <div className="mt-2.5 px-0.5">
            <CopyBar done={view.done} phase={view.phase} critter={view.critter} label={`${view.verb} ${device}`} valueText={`${view.headline}. ${view.detail}`} />
          </div>

          <div className="mt-2 flex min-h-0 flex-1 items-center gap-3">
            {!question && <SpeedCritter critter={view.critter} />}
            <div className="min-w-0 flex-1">
              <p className="truncate text-[15px] font-semibold tabular-nums" title={words.headline}>{words.headline}</p>
              <p className="truncate text-[12.5px] text-muted tabular-nums" title={words.detail}>{words.detail}</p>
            </div>
            {badges}
          </div>
        </>
      )}

      <footer className="flex shrink-0 justify-end gap-2">
        <CopyButtons copy={copy} onLeave={onLeave} detailed={detailed} focus />
      </footer>
    </div>
  );
}
