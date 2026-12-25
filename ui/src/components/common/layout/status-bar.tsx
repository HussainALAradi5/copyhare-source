import type { CheckDto } from "../../../interfaces/dtos/common/health-dto";
import type { HealthDto } from "../../../interfaces/dtos/common/health-dto";
import type { AdbStatusDto } from "../../../interfaces/dtos/devices/adb-status-dto";
import { messageFor } from "../../../services/feedback/messages";

export interface StatusBarProps {
  health: HealthDto | null;
  /** The live ADB status; the health check's answer until it arrives. */
  adb?: AdbStatusDto | null;
  version?: string;
  loading?: boolean;
}

function Check({ label, check, okText }: { label: string; check?: CheckDto; okText: string }) {
  const known = check !== undefined;
  const ok = check?.ok ?? false;
  const text = !known ? "checking" : ok ? okText : "needs attention";
  return (
    <span className="flex items-center gap-1.5" title={known && !ok && check?.code ? messageFor({ code: check.code }) : undefined}>
      <span className={`size-1.5 rounded-full ${!known ? "bg-muted" : ok ? "bg-success" : "bg-warning"}`} aria-hidden />
      <span>
        {label}: {text}
      </span>
    </span>
  );
}

/** The bottom line: health of the app's parts and the version. */
export function StatusBar({ health, adb, version, loading = false }: StatusBarProps) {
  const adbCheck = adb ? { ok: adb.ready, code: adb.errorCode, version: adb.version } : health?.adb;
  const adbText = adb?.installing ? "setting up" : adbCheck?.version ? `ADB ${adbCheck.version}` : "ready";
  return (
    <footer className="relative z-20 flex h-7 shrink-0 items-center gap-5 border-t border-line bg-ground px-5 text-[11px] text-muted" aria-label="Status" aria-busy={loading}>
      <Check label="Data" check={health?.database} okText="ready" />
      <Check label="Android connection" check={adbCheck} okText={adbText} />
      <span className="flex-1" />
      {version && <span>CopyHare {version}</span>}
    </footer>
  );
}
