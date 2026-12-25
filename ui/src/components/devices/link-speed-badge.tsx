import type { LinkSpeed } from "../../interfaces/enums/devices/link-speed";
import { AppIcon } from "../common/icon/app-icon";

export interface LinkSpeedBadgeProps {
  linkSpeed: LinkSpeed;
  note?: string;
}

const USB2_NOTE = "The cable or port is USB 2.0: about 40 MB/s at most. Use a USB 3 data cable in a USB 3 port.";

/** "USB 3" in green, or a warning for a USB 2.0 link with how to fix it; nothing when the speed is unknown. */
export function LinkSpeedBadge({ linkSpeed, note }: LinkSpeedBadgeProps) {
  if (linkSpeed === "unknown") return null;
  if (linkSpeed === "usb2HighSpeed") {
    return (
      <span title={note ?? USB2_NOTE} className="inline-flex items-center gap-1 rounded-full bg-warning/15 px-2.5 py-0.5 text-[12px] font-medium text-warning">
        <AppIcon name="warning" size={12} />
        USB 2.0: about 40 MB/s at most
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 rounded-full bg-success/8 px-2.5 py-0.5 text-[12px] font-medium text-success">
      <AppIcon name="usb" size={12} />
      {linkSpeed === "usb3SuperSpeedPlus" ? "USB 3: fastest" : "USB 3: fast"}
    </span>
  );
}
