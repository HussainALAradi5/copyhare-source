import clsx from "clsx";
import type { HistoryItemDto } from "../../interfaces/dtos/history/history-dtos";
import { formatBytes } from "../../utilities/common/format-bytes";
import { resultTone, resultWords } from "../../utilities/history/history-words";
import { isBetweenDrives, isFromDevice } from "../../utilities/transfers/ends";
import { formatDuration, sourcesName } from "../../utilities/transfers/transfer-words";
import { Button } from "../common/button/button";
import { AppIcon } from "../common/icon/app-icon";
import { DeviceArt } from "../copy-window/device-art";

export interface HistoryRowProps {
  item: HistoryItemDto;
  onOpen: (item: HistoryItemDto) => void;
  onRemove: (item: HistoryItemDto) => void;
}

const TONES = {
  good: { icon: "check", text: "text-success" },
  note: { icon: "info", text: "text-warning" },
  bad: { icon: "error", text: "text-error" },
  off: { icon: "close", text: "text-muted" },
} as const;

/** One ended copy: what, where to, how it went, and how fast. */
export function HistoryRow({ item, onOpen, onRemove }: HistoryRowProps) {
  const name = sourcesName(item.sources);
  const device = item.deviceName ?? "";
  const verb = item.mode === "move" ? "Moved" : "Copied";
  const fromDevice = isFromDevice(item.sources);
  const place = fromDevice ? `${verb} from ${device || "a device"} to ${item.destination.path}` : `${verb} to ${device ? `${device}, ` : ""}${item.destination.path}`;
  const tone = TONES[resultTone(item.status)];
  const time = item.finishedAt && new Date(item.finishedAt).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  const facts = [
    formatBytes(item.sentBytes),
    `${item.sentFiles.toLocaleString("en")} ${item.sentFiles === 1 ? "file" : "files"}`,
    item.durationMs >= 1000 && formatDuration(item.durationMs / 1000),
    item.averageSpeed > 0 && `${formatBytes(item.averageSpeed)}/s`,
  ].filter(Boolean);
  return (
    <li className="group flex items-center gap-2 border-b border-line pr-2 last:border-0">
      <button
        type="button"
        data-history-row
        onClick={() => onOpen(item)}
        onKeyDown={(event) => event.key === "Delete" && onRemove(item)}
        className="flex min-w-0 flex-1 cursor-pointer items-center gap-4 rounded-md px-4 py-3 text-left transition-colors hover:bg-raised"
      >
        <span className="shrink-0 text-teal-text">
          <DeviceArt name={device} media={isBetweenDrives(item) ? "unknown" : undefined} size={30} />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block truncate font-display text-[17px] font-bold">{name}</span>
          <span className="block truncate text-[12.5px] text-muted">{place}</span>
        </span>
        <span className="shrink-0 text-right">
          <span className={clsx("flex items-center justify-end gap-1.5 text-[13px] font-semibold", tone.text)}>
            <AppIcon name={tone.icon} size={14} /> {resultWords(item)}
          </span>
          <span className="block text-[12px] tabular-nums text-muted">{facts.join(" · ")}</span>
        </span>
        <span className="w-11 shrink-0 text-right text-[12px] tabular-nums text-muted">{time}</span>
      </button>
      <Button variant="ghost" className="px-2.5!" label={`Remove ${name} from history`} onClick={() => onRemove(item)}>
        <AppIcon name="delete" size={16} />
      </Button>
    </li>
  );
}
