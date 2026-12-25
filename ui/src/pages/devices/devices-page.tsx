import { useNavigate } from "react-router";
import { AdbStatusBanner } from "../../components/devices/adb-status-banner";
import { DeviceList } from "../../components/devices/device-list";
import { ErrorState } from "../../components/common/feedback/error-state";
import { Skeleton } from "../../components/common/feedback/skeleton";
import { Slide } from "../../components/common/motion/slide";
import { messageFor } from "../../services/feedback/messages";
import { Switch } from "../../components/common/form/switch";
import { useSettingsStore } from "../../stores/settings/settings-store";
import { useDevicesStore } from "../../stores/devices/devices-store";

/** Every device and drive, grouped, with the "Show emulators" switch. */
export function DevicesPage() {
  const navigate = useNavigate();
  const { settings, change } = useSettingsStore();
  const { devices, adb, loaded, error, reload, installAdb, chooseAdb, restartAdb } = useDevicesStore();
  return (
    <div className="flex flex-col gap-6">
      <Slide className="flex flex-wrap items-end justify-between gap-4">
        <h1 className="font-display text-[34px] font-bold leading-tight">Devices</h1>
        {settings && (
          <div className="flex items-center gap-1 text-[13px]">
            <span aria-hidden>Show emulators</span>
            <Switch label="Show emulators" checked={settings.showEmulators} onChange={(on) => void change("showEmulators", on)} />
          </div>
        )}
      </Slide>
      <AdbStatusBanner status={adb} onInstall={() => void installAdb()} onChoosePath={() => void chooseAdb()} onRestart={() => void restartAdb()} />
      {error && <ErrorState message={messageFor(error)} onRetry={() => void reload()} />}
      {!loaded ? (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-3">
          {[0, 1, 2].map((i) => (
            <Skeleton key={i} className="h-[150px] rounded-[18px]" />
          ))}
        </div>
      ) : (
        <DeviceList devices={devices} onOpen={(d) => void navigate(`/devices/${d.id}`)} />
      )}
    </div>
  );
}
