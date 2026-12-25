import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { Link } from "react-router";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { isReady } from "../../interfaces/enums/devices/device-state";
import { browseService } from "../../services/browse/browse-service";
import { isToPc } from "../../utilities/transfers/ends";
import { lastPcFolder } from "../../utilities/transfers/last-destination";
import { baseName } from "../../utilities/transfers/transfer-words";
import { Button } from "../common/button/button";
import { AppIcon } from "../common/icon/app-icon";

interface PickerProps {
  destination?: LocationDto;
  onChange: (destination: LocationDto | undefined) => void;
}

/** Where files of this PC go: a folder on a device, or another folder or drive of this PC. */
export function AnyDestination(props: PickerProps & { devices: DeviceDto[]; onLeave: () => void }) {
  const { destination, onChange } = props;
  const [thisPc, setThisPc] = useState(isToPc(destination));
  const options = [
    { toPc: false, label: "A device" },
    { toPc: true, label: "This PC and its drives" },
  ];
  return (
    <>
      <div role="radiogroup" aria-label="Where to" className="inline-flex w-fit rounded-full border border-line p-1">
        {options.map(({ toPc, label }) => (
          <button
            key={label}
            type="button"
            role="radio"
            aria-checked={thisPc === toPc}
            onClick={() => {
              if (thisPc === toPc) return;
              setThisPc(toPc);
              onChange(undefined);
            }}
            className={`rounded-full px-4 py-1 text-[13px] ${thisPc === toPc ? "brand-bg" : "text-muted"}`}
          >
            {label}
          </button>
        ))}
      </div>
      {thisPc ? <PcDestination {...props} /> : <DeviceDestination {...props} />}
    </>
  );
}

/** Where files from the PC go: a device and a folder on it. */
function DeviceDestination({ devices, destination, onChange, onLeave }: PickerProps & { devices: DeviceDto[]; onLeave: () => void }) {
  return (
    <>
      <div className="flex gap-2">
        <select
          aria-label="Device"
          value={destination?.deviceId ?? ""}
          onChange={(e) => onChange({ kind: "device", deviceId: e.target.value, path: destination?.path ?? "/sdcard" })}
          className="sheet rounded-md px-2 py-1.5 text-[14px]"
        >
          <option value="" disabled>
            Choose a device
          </option>
          {devices.map((d) => (
            <option key={d.id} value={d.id} disabled={!isReady(d.state)}>
              {d.displayName}
            </option>
          ))}
        </select>
        <input
          aria-label="Folder on the device"
          value={destination?.path ?? ""}
          disabled={!destination}
          onChange={(e) => destination && onChange({ ...destination, path: e.target.value })}
          className="sheet min-w-0 flex-1 rounded-md px-2 py-1.5 font-mono text-[13px]"
        />
      </div>
      {!devices.some((d) => isReady(d.state)) && (
        <p className="text-[13px] text-muted">
          No device is ready.{" "}
          <Link to="/setup" onClick={onLeave} className="font-semibold text-brand underline">
            How to connect one
          </Link>
        </p>
      )}
    </>
  );
}

/** A place on this PC: the user's folders, its drives, the last one used, or any other PC folder. */
export function PcDestination({ destination, onChange }: PickerProps) {
  const [folders, setFolders] = useState<{ label: string; location: LocationDto }[]>([]);
  useEffect(() => {
    let live = true;
    browseService.storageRoots().then(
      (roots) => live && setFolders(roots.filter((r) => !r.isRestricted).map(({ label, location }) => ({ label, location }))),
      // Without the list, "Choose a folder" still works.
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  const last = lastPcFolder();
  const shown: typeof folders =
    last && !folders.some((f) => f.location.path === last) ? [{ label: baseName(last), location: { kind: "pc", path: last } }, ...folders] : folders;

  const choose = async () => {
    const picked = await open({ directory: true, title: "Choose a folder on this PC" });
    if (typeof picked === "string") onChange({ kind: "pc", path: picked });
  };

  return (
    <>
      <div role="group" aria-label="Folders on this PC" className="flex flex-wrap items-center gap-2">
        {shown.map((folder) => (
          <button
            key={folder.location.path}
            type="button"
            aria-pressed={folder.location.path === destination?.path}
            title={folder.location.path}
            onClick={() => onChange(folder.location)}
            className={`rounded-full border px-3 py-1 text-[13px] transition-colors ${folder.location.path === destination?.path ? "brand-bg border-transparent" : "border-line hover:border-text"}`}
          >
            {folder.label}
          </button>
        ))}
        <Button onClick={() => void choose()}>
          <AppIcon name="folder" size={16} /> Choose a folder
        </Button>
      </div>
      {destination && <p className="break-all font-mono text-[13px] text-muted">{destination.path}</p>}
    </>
  );
}
