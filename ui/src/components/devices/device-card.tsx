import { motion } from "motion/react";
import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { isDrive } from "../../interfaces/enums/devices/device-kind";
import { MOTION } from "../../constants/ui/motion";
import { AppIcon } from "../common/icon/app-icon";
import type { IconName } from "../../constants/ui/icons";
import { DeviceStateBadge } from "./device-state-badge";
import { LinkSpeedBadge } from "./link-speed-badge";
import { StorageBar } from "./storage-bar";
import { nextStep } from "../../utilities/devices/device-words";
import { deviceColor, tintStyle } from "../../utilities/devices/device-color";

export interface DeviceCardProps {
  device: DeviceDto;
  onOpen: (device: DeviceDto) => void;
}

const KIND_ICON: Record<DeviceDto["kind"], IconName> = {
  androidDevice: "phone",
  mtpOnly: "phone",
  emulator: "emulator",
  localDrive: "drive",
  removableDrive: "usb",
};

/** A device or drive as a sheet with its carbon copy in the device's colour: name, state in words, link speed,
 *  free space, and the next step when not ready. */
export function DeviceCard({ device, onOpen }: DeviceCardProps) {
  const step = nextStep(device);
  const subtitle = device.nickname ? device.model : isDrive(device.kind) ? device.storageRoots[0]?.fileSystem : device.brand;
  return (
    <motion.button
      type="button"
      data-device-card
      onClick={() => onOpen(device)}
      whileHover={{ y: -MOTION.distance.lift }}
      whileTap={{ scale: 0.98 }}
      transition={MOTION.spring.press}
      style={tintStyle(deviceColor(device.serial))}
      className="sheet carbon group relative flex w-full cursor-pointer flex-col gap-3 overflow-visible rounded-[18px] p-4 pl-5 text-left"
    >
      <span className="flex items-start gap-3">
        <span aria-hidden className="absolute inset-y-0 left-0 w-[5px] rounded-l-[18px] bg-[var(--hd-copy-tint)]" />
        <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-[var(--hd-copy-tint)] text-[var(--hd-on-tint)]">
          <AppIcon name={KIND_ICON[device.kind]} size={20} />
        </span>
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="truncate font-display text-[19px] font-bold leading-tight">{device.displayName}</span>
          {subtitle && <span className="truncate text-[12px] text-muted">{subtitle}</span>}
        </span>
        <AppIcon name="next" size={16} className="mt-1 text-muted transition-transform group-hover:translate-x-0.5" />
      </span>
      <span className="flex flex-wrap items-center gap-2">
        <DeviceStateBadge state={device.state} problem={device.problem} />
        <LinkSpeedBadge linkSpeed={device.linkSpeed} />
      </span>
      {step ? (
        <span className="text-[13px] font-medium text-brand">{step}</span>
      ) : (
        device.storageRoots[0] && <StorageBar root={device.storageRoots[0]} compact />
      )}
    </motion.button>
  );
}
