import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useNavigate, useParams } from "react-router";
import { Button } from "../../components/common/button/button";
import { ErrorState } from "../../components/common/feedback/error-state";
import { Skeleton } from "../../components/common/feedback/skeleton";
import { AppIcon } from "../../components/common/icon/app-icon";
import { Slide } from "../../components/common/motion/slide";
import { nextStep } from "../../utilities/devices/device-words";
import { DeviceStateBadge } from "../../components/devices/device-state-badge";
import { LinkSpeedBadge } from "../../components/devices/link-speed-badge";
import { StorageBar } from "../../components/devices/storage-bar";
import { useDeviceDetail } from "../../hooks/devices/use-device-detail";
import { isAndroid } from "../../interfaces/enums/devices/device-kind";
import { isReady } from "../../interfaces/enums/devices/device-state";
import { messageFor } from "../../services/feedback/messages";
import { useDevicesStore } from "../../stores/devices/devices-store";
import { deviceColor, tintStyle } from "../../utilities/devices/device-color";

/** Everything about one device or drive, and the fix when it is not ready. */
export function DeviceDetailPage() {
  const { deviceId = "" } = useParams();
  const navigate = useNavigate();
  const rename = useDevicesStore((s) => s.rename);
  const { details, listed, error, loading, reload } = useDeviceDetail(deviceId);
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState("");
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key === "F2" && details) {
        event.preventDefault();
        setName(details.nickname ?? "");
        setEditing(true);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [details]);

  useEffect(() => {
    if (editing) input.current?.select();
  }, [editing]);

  const save = async () => {
    if (await rename(deviceId, name)) {
      setEditing(false);
      void reload();
    }
  };
  const onNameKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter") void save();
    if (event.key === "Escape") setEditing(false);
  };

  if (!details && loading) {
    return (
      <div className="flex flex-col gap-4">
        <Skeleton className="h-10 w-72" />
        <Skeleton className="h-40 rounded-[18px]" />
      </div>
    );
  }
  if (!listed && (!details || error?.code === "DEVICE_NOT_FOUND")) {
    return (
      <div className="flex flex-col items-start gap-4">
        <h1 className="font-display text-[30px] font-bold">{details?.displayName ?? "This device"} is not connected</h1>
        <Button onClick={() => void navigate("/")}>Back to the desk</Button>
      </div>
    );
  }
  if (!details) return <ErrorState message={messageFor(error ?? { code: "INTERNAL_ERROR" })} onRetry={() => void reload()} />;

  const device = listed ? { ...details, ...listed } : details;
  const step = nextStep(device);
  return (
    <div className="flex flex-col gap-6" style={tintStyle(deviceColor(device.serial))}>
      <Slide className="flex flex-col gap-2">
        <button type="button" onClick={() => void navigate(-1)} className="flex w-fit items-center gap-1 text-[13px] text-muted hover:text-text">
          <AppIcon name="back" size={14} />
          Back
        </button>
        {editing ? (
          <input
            ref={input}
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={onNameKey}
            onBlur={() => setEditing(false)}
            maxLength={40}
            aria-label="Nickname (empty clears it)"
            placeholder={device.model}
            className="sheet h-12 max-w-md rounded-xl px-3 font-display text-[28px] font-bold"
          />
        ) : (
          <div className="flex items-center gap-2">
            <h1 className="font-display text-[34px] font-bold leading-tight">{device.displayName}</h1>
            <Button variant="ghost" label="Rename (F2)" onClick={() => { setName(device.nickname ?? ""); setEditing(true); }}>
              <AppIcon name="rename" size={16} />
            </Button>
          </div>
        )}
        <div className="flex flex-wrap items-center gap-2 text-[13px] text-muted">
          <DeviceStateBadge state={device.state} problem={device.problem} />
          <LinkSpeedBadge linkSpeed={device.linkSpeed} note={details.linkSpeedNote} />
          {device.nickname && <span>{device.model}</span>}
          {details.androidVersion && <span>Android {details.androidVersion}</span>}
        </div>
      </Slide>

      {details.linkSpeedNote && (
        <div role="note" className="sheet flex items-start gap-3 rounded-[18px] border-warning/40 p-4">
          <AppIcon name="warning" className="mt-0.5 shrink-0 text-warning" />
          <p>{details.linkSpeedNote}</p>
        </div>
      )}

      {step && isAndroid(device.kind) && (
        <div className="sheet flex flex-wrap items-center gap-3 rounded-[18px] p-4">
          <p className="flex-1">{device.problem ? messageFor({ code: device.problem }) : step}</p>
          <Button variant="primary" onClick={() => void navigate(`/devices/${device.id}/setup`)}>
            Open the setup guide
          </Button>
        </div>
      )}

      {isReady(device.state) && device.storageRoots.length > 0 && (
        <section aria-label="Storage" className="sheet carbon mr-2 flex flex-col gap-4 rounded-[18px] p-5">
          <h2 className="eyebrow">Storage</h2>
          {device.storageRoots.map((root) => (
            <StorageBar key={root.path} root={root} />
          ))}
        </section>
      )}

      {details.lastDestinations.length > 0 && (
        <section aria-label="Last destinations" className="flex flex-col gap-2">
          <h2 className="eyebrow">Last destinations</h2>
          <ul className="flex flex-col gap-1 text-[13px]">
            {details.lastDestinations.map((path) => (
              <li key={path} className="font-mono text-muted">{path}</li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
