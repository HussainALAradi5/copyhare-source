import { useCallback, useEffect, useState } from "react";
import type { DeviceDetailsDto } from "../../interfaces/dtos/devices/device-dto";
import { toAppError, type AppError } from "../../services/common/app-error";
import { deviceService } from "../../services/devices/device-service";
import { useDevicesStore } from "../../stores/devices/devices-store";

/** Details of one device; reloads when its state or name changes in the live list, and on Retry. */
export function useDeviceDetail(deviceId: string) {
  const listed = useDevicesStore((s) => s.devices.find((d) => d.id === deviceId));
  const [details, setDetails] = useState<DeviceDetailsDto | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [attempt, setAttempt] = useState(0);
  const watchKey = listed ? `${listed.state}|${listed.displayName}|${listed.linkSpeed}` : "gone";

  useEffect(() => {
    let current = true;
    deviceService.details(deviceId).then(
      (loaded) => {
        if (!current) return;
        setDetails(loaded);
        setError(null);
      },
      (reason: unknown) => current && setError(toAppError(reason)),
    );
    return () => {
      current = false;
    };
  }, [deviceId, watchKey, attempt]);

  const reload = useCallback(() => setAttempt((n) => n + 1), []);
  return { details, listed, error, loading: details === null && error === null, reload };
}
