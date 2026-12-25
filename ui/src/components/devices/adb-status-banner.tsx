import type { AdbStatusDto } from "../../interfaces/dtos/devices/adb-status-dto";
import { messageFor } from "../../services/feedback/messages";
import { Button } from "../common/button/button";
import { AppIcon } from "../common/icon/app-icon";
import { Expand } from "../common/motion/expand";

export interface AdbStatusBannerProps {
  status: AdbStatusDto | null;
  onInstall: () => void;
  onChoosePath: () => void;
  onRestart: () => void;
}

/** Shows only while ADB is not ready: setting up, not available, or another server version. */
export function AdbStatusBanner({ status, onInstall, onChoosePath, onRestart }: AdbStatusBannerProps) {
  const show = status !== null && (!status.ready || status.installing);
  return (
    <Expand open={show}>
      {status && (
        <div role="status" className="sheet flex flex-wrap items-center gap-3 rounded-[18px] p-4">
          {status.installing ? (
            <>
              <span className="size-4 animate-spin rounded-full border-2 border-brand-fill border-t-transparent motion-reduce:animate-none" aria-hidden />
              <p className="flex-1">Setting up the Android connection. Drives work meanwhile.</p>
            </>
          ) : (
            <>
              <AppIcon name="warning" className="shrink-0 text-warning" />
              <p className="flex-1">{messageFor({ code: status.errorCode ?? "ADB_NOT_AVAILABLE" })}</p>
              {status.errorCode === "ADB_SERVER_CONFLICT" ? (
                <Button variant="primary" onClick={onRestart}>
                  Restart ADB
                </Button>
              ) : (
                <>
                  <Button onClick={onChoosePath}>Choose adb.exe</Button>
                  <Button variant="primary" onClick={onInstall}>
                    <AppIcon name="retry" size={16} />
                    Retry
                  </Button>
                </>
              )}
            </>
          )}
        </div>
      )}
    </Expand>
  );
}
