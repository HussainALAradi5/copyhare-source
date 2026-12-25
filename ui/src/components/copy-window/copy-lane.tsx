import { motion } from "motion/react";
import { memo, useEffect } from "react";
import { useCopy } from "../../hooks/copy-window/use-copy";
import { useHovered } from "../../hooks/copy-window/use-hovered";
import type { CopyColor } from "../../utilities/devices/device-color";
import type { LaneState } from "../../utilities/copy-window/together";
import { baseName } from "../../utilities/transfers/transfer-words";
import { isFromDevice } from "../../utilities/transfers/ends";
import { AppIcon } from "../common/icon/app-icon";
import { FirstButton } from "../transfers/first-button";
import { LimitMenu } from "../transfers/limit-menu";
import { SpeedBadges } from "../transfers/speed-badges";
import { CopyBar } from "./copy-bar";
import { CopyButtons } from "./copy-buttons";
import { DeviceArt } from "./device-art";
import { WindowButton } from "./window-button";

export interface CopyLaneProps {
  pasteId: string;
  color: CopyColor;
  /** Another copy is going too, so one can go first. */
  several: boolean;
  onState: (pasteId: string, state: LaneState) => void;
  onLeave: (pasteId: string) => void;
  onOpen: (pasteId: string) => void;
}

const QUESTIONS = ["conflict", "noSpace", "tooLarge", "failed", "notes"];

/** One of several copies: its own flight, words, and buttons. */
export const CopyLane = memo(function CopyLane({ pasteId, color, several, onState, onLeave, onOpen }: CopyLaneProps) {
  const [hovered, hover] = useHovered();
  const leave = () => onLeave(pasteId);
  const copy = useCopy(pasteId, { onLeave: leave, hovered, among: true });
  const { paste, job, progress, view, words, running, name } = copy;
  const phase = view?.phase ?? "preparing";
  const asking = copy.asking !== null || QUESTIONS.includes(phase) || view?.asks === true;
  const done = view?.done ?? 0;
  const totalBytes = progress?.totalBytes ?? job?.totalBytes ?? 0;
  const speed = progress?.currentSpeed ?? 0;
  const eta = progress?.eta;
  const jobId = job?.id;
  const canPause = view?.pause === "pause";
  const goesFirst = job?.goesFirst ?? false;
  const speedLimit = job?.speedLimit ?? 0;
  const pausing = view?.pausing ?? false;
  const device = paste?.deviceName ?? "";
  const fromDevice = paste ? isFromDevice(paste.sources) : false;
  const target = `${fromDevice ? "from" : "to"} ${device}`;
  useEffect(() => {
    onState(pasteId, { name, color, phase, done, totalBytes, speed, eta, jobId, canPause, pausing, asking, target, goesFirst, speedLimit });
  }, [onState, pasteId, name, color, target, phase, done, totalBytes, speed, eta, jobId, canPause, pausing, asking, goesFirst, speedLimit]);

  const verb = view ? `${view.verb} ${device}` : "Getting ready";
  return (
    <motion.li
      layout="position"
      aria-label={name || undefined}
      {...hover}
      initial={{ opacity: 0, y: 14 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, x: 40, transition: { duration: 0.18 } }}
      transition={{ duration: 0.28, ease: "easeOut" }}
      className="shrink-0 border-t border-line pt-2"
      style={{ height: asking ? 136 : 94 }}
    >
      {paste && view && (
        <>
          <p className="flex h-8 items-center gap-2 whitespace-nowrap">
            <span className="shrink-0" style={{ color: `var(--hd-copy-${color})` }}>
              <AppIcon name={paste.mode === "move" ? "cut" : "folder"} size={16} />
            </span>
            <span className="max-w-[150px] shrink-0 truncate font-medium" title={paste.sources.map((s) => s.path).join("\n")}>{name}</span>
            <span aria-label="to" className="text-muted">→</span>
            <span className="min-w-0 flex-1 truncate text-[12px] text-muted" title={paste.destination.path}>
              {baseName(paste.destination.path) || paste.destination.path}
            </span>
            {running && !asking && (
              <span className="flex shrink-0">
                {job && several && <FirstButton name={name} first={goesFirst} onFirst={copy.goFirst} />}
                {job && <LimitMenu name={name} limit={speedLimit} onLimit={copy.setLimit} />}
                {view.pause === "pause" && <WindowButton icon="pause" label={`Pause ${name}`} title="Pause" onClick={() => copy.pause(false)} />}
                {view.pause === "now" && (
                  <button type="button" onClick={() => copy.pause(true)} className="rounded-md px-2 py-1 text-[12px] font-semibold text-accent hover:bg-line">Pause now</button>
                )}
                {phase === "paused" && <WindowButton icon="play" label={`Resume ${name}`} title="Resume" onClick={copy.resume} />}
                <WindowButton icon="maximize" label={`Details of ${name}`} title="Details" onClick={() => onOpen(pasteId)} />
              </span>
            )}
            {!asking && (
              <WindowButton icon="close" label={running ? `Cancel ${name}` : `Close ${name}`} title={running ? "Cancel" : "Close"} onClick={running ? copy.cancel : leave} />
            )}
          </p>
          <div className="mt-1.5 flex items-center gap-3 pl-2.5 text-teal-text">
            {fromDevice && <DeviceArt name={device} media={paste.driveMedia} size={18} />}
            <div className="flex-1">
              <CopyBar done={view.done} phase={view.phase} color={color} critter={view.critter} label={`${name}: ${verb}`} valueText={`${view.headline}. ${view.detail}`} />
            </div>
            {fromDevice ? <AppIcon name="folderOpen" size={18} /> : <DeviceArt name={device} media={paste.driveMedia} size={18} />}
          </div>
          <div className="mt-1.5 flex h-5 items-center gap-1.5">
            <p className="min-w-0 flex-1 truncate text-[12.5px] tabular-nums" title={`${words.headline} · ${words.detail}`}>
              <b className="font-semibold">{words.headline}</b> <span className="text-muted">{words.detail}</span>
            </p>
            {running && <SpeedBadges first={goesFirst} limit={speedLimit} />}
          </div>
          {asking && (
            <div className="mt-1.5 flex justify-end gap-2">
              <CopyButtons copy={copy} onLeave={leave} />
            </div>
          )}
        </>
      )}
    </motion.li>
  );
});
