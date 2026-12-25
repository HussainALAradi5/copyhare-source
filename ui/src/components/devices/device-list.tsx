import type { KeyboardEvent } from "react";
import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { isAndroid } from "../../interfaces/enums/devices/device-kind";
import { StaggerList } from "../common/motion/stagger-list";
import { DeviceCard } from "./device-card";

export interface DeviceListProps {
  devices: DeviceDto[];
  onOpen: (device: DeviceDto) => void;
}

const GROUPS: Array<{ title: string; match: (d: DeviceDto) => boolean }> = [
  { title: "Devices", match: (d) => isAndroid(d.kind) },
  { title: "Drives", match: (d) => d.kind === "removableDrive" },
  { title: "This PC", match: (d) => d.kind === "localDrive" },
];

/** Moves focus between cards with the arrow keys; Enter opens. */
function moveFocus(event: KeyboardEvent<HTMLElement>) {
  const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[event.key];
  if (!step) return;
  const cards = Array.from(event.currentTarget.querySelectorAll<HTMLElement>("[data-device-card]"));
  const index = cards.indexOf(document.activeElement as HTMLElement);
  if (index < 0) return;
  event.preventDefault();
  cards[Math.min(cards.length - 1, Math.max(0, index + step))]?.focus();
}

/** Devices grouped as Devices, Drives, and This PC. */
export function DeviceList({ devices, onOpen }: DeviceListProps) {
  return (
    <div className="flex flex-col gap-6" onKeyDown={moveFocus}>
      {GROUPS.map(({ title, match }) => {
        const items = devices.filter(match);
        if (items.length === 0) return null;
        return (
          <section key={title} aria-label={title} className="flex flex-col gap-3">
            <h2 className="eyebrow">{title}</h2>
            <StaggerList className="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-x-6 gap-y-5 pb-2 pr-2">
              {items.map((device) => (
                <DeviceCard key={device.id} device={device} onOpen={onOpen} />
              ))}
            </StaggerList>
          </section>
        );
      })}
    </div>
  );
}
