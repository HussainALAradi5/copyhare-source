import type { PasteDto } from "../../interfaces/dtos/shell/shell-dtos";
import type { SpeedSampleDto, TransferJobDto, TransferProgressDto, TransferReportDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { barStyleChoice } from "../../services/settings/display-settings";
import { formatBytes } from "../../utilities/common/format-bytes";
import type { CopyView } from "../../utilities/copy-window/copy-view";
import { longCopyWords } from "../../utilities/copy-window/long-copy";
import { isFromDevice } from "../../utilities/transfers/ends";
import { timeLeftWords, sourcesName } from "../../utilities/transfers/transfer-words";
import { AppIcon } from "../common/icon/app-icon";
import { SpeedGraph } from "../history/speed-graph";
import { CopyBar } from "./copy-bar";
import { DeviceArt } from "./device-art";
import { EndCard } from "./end-card";
import { FlightRoute } from "./flight-route";
import { LongCopyDoodle } from "./long-copy-doodle";
import { SpeedCritter } from "./speed-critter";

export interface DetailedViewProps {
  paste: PasteDto;
  view: CopyView;
  /** A question or an error takes the place of the speed. */
  words: { headline: string; detail: string };
  asking: boolean;
  job?: TransferJobDto;
  progress?: TransferProgressDto;
  report?: TransferReportDto;
  samples: SpeedSampleDto[];
}

const count = (n: number) => n.toLocaleString("en");
const MOOD = { turtle: "Slow and steady", rabbit: "Quick", fast: "Flying" };

/** The large view of one copy: both ends as cards, the flight between them, and the numbers. */
export function DetailedView({ paste, view, words, asking, job, progress, report, samples }: DetailedViewProps) {
  const classic = barStyleChoice.use() === "classic";
  const device = paste.deviceName;
  const fromDevice = isFromDevice(paste.sources);
  const move = paste.mode === "move";
  const offline = view.phase === "waiting";
  const landed = view.phase === "done" || view.phase === "notes";
  const speeding = !asking && !view.pausing && progress?.status === "running" && words.headline === view.headline;
  const removed = progress?.removedOriginals ?? job?.removedOriginals ?? 0;
  const art = <DeviceArt name={device} media={paste.driveMedia} size={34} />;
  const folder = <AppIcon name={move ? "cut" : "folder"} size={24} />;
  const mood = view.critter === "turtle" || view.critter === "rabbit" || view.critter === "fast" ? MOOD[view.critter] : "";
  const average = report?.averageSpeed ?? progress?.averageSpeed ?? 0;
  const perSecond = report?.filesPerSecond ?? progress?.filesPerSecond ?? 0;
  const facts = [
    job && `${formatBytes(progress?.sentBytes ?? job.sentBytes)} of ${formatBytes(progress?.totalBytes ?? job.totalBytes)}`,
    average > 0 && `average ${formatBytes(average)}/s`,
    perSecond >= 1 && `${count(Math.round(perSecond))} files a second`,
    move && `${count(removed)} originals removed`,
  ].filter(Boolean);
  const left = timeLeftWords(progress?.eta);
  const pause = longCopyWords(progress?.eta);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 justify-between">
        <EndCard
          tag={move ? "Move from" : "From"}
          name={fromDevice ? device : sourcesName(paste.sources)}
          path={paste.sources.map((s) => s.path).join(", ")}
          icon={fromDevice ? art : folder}
          isDevice={fromDevice}
          offline={offline && fromDevice}
        />
        <EndCard
          tag="To"
          name={fromDevice ? "This PC" : device}
          path={paste.destination.path}
          icon={fromDevice ? <AppIcon name="folder" size={24} /> : art}
          isDevice={!fromDevice}
          offline={offline && !fromDevice}
          landed={landed}
        />
      </div>
      {classic ? (
        <div className="flex h-24 shrink-0 flex-col justify-center gap-2 px-1">
          <CopyBar done={view.done} phase={view.phase} critter={view.critter} label={`${view.verb} ${device}`} valueText={`${view.headline}. ${view.detail}`} tall />
          <p className="flex justify-between text-[12px] text-muted tabular-nums">
            <span>{count(progress?.sentFiles ?? job?.sentFiles ?? 0)} done</span>
            <span>{count(progress?.totalFiles ?? job?.totalFiles ?? 0)} files</span>
          </p>
        </div>
      ) : (
        <FlightRoute done={view.done} phase={view.phase} label={`${view.verb} ${device}`} valueText={`${view.headline}. ${view.detail}`} />
      )}
      <div className="mt-2 flex min-h-20 items-center gap-2">
        <span className="grid w-24 shrink-0 place-items-center">{!asking && <SpeedCritter critter={view.critter} large />}</span>
        {speeding ? (
          <div className="min-w-0 flex-1 text-center tabular-nums">
            <p className="text-[28px] font-bold leading-none">{formatBytes(progress.currentSpeed)}/s</p>
            <p className="mt-1 truncate text-[12.5px] font-semibold">{[mood, pause].filter(Boolean).join(" · ")}</p>
            <p className="mt-0.5 truncate text-[12.5px] text-muted">
              {[`${count(progress.sentFiles)} of ${count(progress.totalFiles)} files`, left].filter(Boolean).join(" · ")}
            </p>
          </div>
        ) : (
          <div className="min-w-0 flex-1 text-center">
            <p className="line-clamp-2 text-[16px] font-semibold tabular-nums">{words.headline}</p>
            <p className="mt-0.5 line-clamp-2 text-[12.5px] text-muted tabular-nums">{words.detail}</p>
          </div>
        )}
        <LongCopyDoodle secondsLeft={speeding ? progress.eta : undefined} />
      </div>
      <div className="mt-2 h-10 px-1">
        <SpeedGraph samples={samples} average={average} device={device} small />
      </div>
      <p className="mt-1.5 truncate text-center text-[12px] text-muted tabular-nums">{landed ? "" : facts.join(" · ")}</p>
      <p className="mt-0.5 truncate text-center text-[12px] text-muted" title={progress?.currentItem}>{speeding ? progress.currentItem : ""}</p>
    </div>
  );
}
