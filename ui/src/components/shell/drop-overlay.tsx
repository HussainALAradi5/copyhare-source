import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect } from "react";
import { MOTION } from "../../constants/ui/motion";
import { useFileDrop } from "../../hooks/shell/use-file-drop";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import { toAppError } from "../../services/common/app-error";
import { messageFor, notify } from "../../services/feedback";
import { shellService } from "../../services/shell/shell-service";
import { announce } from "../../stores/common/announcer-store";
import { useDevicesStore } from "../../stores/devices/devices-store";
import { useShellStore } from "../../stores/shell/shell-store";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { deviceColor, tintStyle } from "../../utilities/devices/device-color";
import { sendTargets } from "../../utilities/transfers/last-destination";
import { baseName } from "../../utilities/transfers/transfer-words";
import { AppIcon } from "../common/icon/app-icon";

interface DropTarget {
  id: string;
  name: string;
  serial: string;
  location: LocationDto;
}

/** Where files dragged from Explorer can go: the open device folder, then each ready device. Dropping
 *  anywhere else asks where (copyhare-docs: ui/components/shell/drop-overlay.md). */
export function DropOverlay() {
  const devices = useDevicesStore((s) => s.devices);
  const openFolder = useShellStore((s) => s.openFolder);
  const reduced = useReducedMotion();

  const targets: DropTarget[] = sendTargets(devices).flatMap(({ device, location }) => {
    const open = openFolder?.deviceId === device.id ? openFolder : null;
    return [open, open?.path === location.path ? null : location]
      .filter((l): l is LocationDto => l !== null)
      .map((l) => ({ id: `${device.id}:${l.path}`, name: device.displayName, serial: device.serial, location: l }));
  });

  const send = async (paths: string[], id: string | null) => {
    const target = targets.find((t) => t.id === id)?.location;
    if (!target) {
      useTransfersStore.getState().openSheet({ sources: paths.map((path) => ({ kind: "pc", path })), destination: targets[0]?.location });
      return;
    }
    try {
      await shellService.sendFiles(paths, target);
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
    }
  };
  const drag = useFileDrop((paths, id) => void send(paths, id));

  const over = targets.find((t) => t.id === drag?.over);
  const words = over && `Drop to send to ${over.name}, ${over.location.path}`;
  useEffect(() => {
    if (words) announce(words);
  }, [words]);

  const files = drag !== null && drag.paths.length > 0;
  const what = drag?.paths.length === 1 ? baseName(drag.paths[0]!) : `${drag?.paths.length} items`;
  return (
    <AnimatePresence>
      {drag && (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: MOTION.duration.fast }}
          className="fixed inset-0 z-50 flex flex-col items-center justify-center gap-7 bg-ground/85 p-10 backdrop-blur-md"
        >
          <h2 className="max-w-full truncate font-display text-[28px] font-bold">{files ? `Drop ${what} onto…` : "Drop files or folders"}</h2>
          {files && (
            <>
              <ul className="flex max-w-[900px] flex-wrap justify-center gap-5">
                {targets.map((target) => (
                  <motion.li
                    key={target.id}
                    data-drop-target={target.id}
                    animate={{ scale: !reduced && over?.id === target.id ? 1.03 : 1 }}
                    transition={MOTION.spring.press}
                    style={tintStyle(deviceColor(target.serial))}
                    className={`flex h-40 w-64 flex-col items-center justify-center gap-2 rounded-[18px] border-2 border-dashed border-[var(--hd-copy-tint)] p-4 text-center ${
                      over?.id === target.id ? "bg-[var(--hd-copy-tint)] text-[var(--hd-on-tint)]" : "sheet"
                    }`}
                  >
                    <AppIcon name="phone" size={28} />
                    <span className="max-w-full truncate font-display text-xl font-bold">{target.name}</span>
                    <span className="max-w-full truncate font-mono text-[12px]">{target.location.path}</span>
                  </motion.li>
                ))}
              </ul>
              <p className="text-muted">{targets.length > 0 ? "or anywhere else to choose the folder" : "Connect your device to send them. Drop to choose what goes."}</p>
            </>
          )}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
