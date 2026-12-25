import type { TransferPlanDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { formatBytes } from "../../utilities/common/format-bytes";
import { formatDuration } from "../../utilities/transfers/transfer-words";
import { AppIcon } from "../common/icon/app-icon";
import { Skeleton } from "../common/feedback/skeleton";

export interface PlanSummaryProps {
  plan: TransferPlanDto | null;
  planning: boolean;
  /** Where the copies go: "on AYN Thor", "in Downloads". */
  place: string;
  /** Lanes mean something only on the way to or from a device. */
  showLanes?: boolean;
  freeLabel: string;
  skipTooLarge: boolean;
  onSkipTooLarge: (skip: boolean) => void;
}

const number = new Intl.NumberFormat();

/** Counts from the plan, the space bar, and files too large for FAT32. */
export function PlanSummary({ plan, planning, place, showLanes = true, freeLabel, skipTooLarge, onSkipTooLarge }: PlanSummaryProps) {
  if (!plan) return planning ? <Skeleton className="h-28 w-full rounded-lg" /> : null;
  const nothing = plan.totalFiles === 0;
  const free = plan.freeBytes;
  const used = free === undefined ? 0 : Math.min(1, plan.totalBytes / Math.max(1, free));
  return (
    <section aria-label="Plan" aria-busy={planning} className={`flex flex-col gap-3 transition-opacity ${planning ? "opacity-60" : ""}`}>
      {nothing ? (
        <p className="flex items-center gap-2 font-medium text-success">
          <AppIcon name="check" /> Everything is already {place}.
        </p>
      ) : (
        <dl className="grid grid-cols-2 gap-x-4 gap-y-1 text-[14px]">
          <dt className="text-muted">To copy</dt>
          <dd className="font-medium tabular-nums">
            {number.format(plan.totalFiles)} files · {formatBytes(plan.totalBytes)}
          </dd>
          {plan.estimatedSeconds !== undefined && (
            <>
              <dt className="text-muted">Time</dt>
              <dd className="tabular-nums" title="From your earlier copies here">
                About {formatDuration(plan.estimatedSeconds)}
              </dd>
            </>
          )}
          {plan.alreadyThereFiles > 0 && (
            <>
              <dt className="text-muted">Already there</dt>
              <dd className="tabular-nums">
                {number.format(plan.alreadyThereFiles)} files · {formatBytes(plan.alreadyThereBytes)}
              </dd>
            </>
          )}
          {showLanes && (
            <>
              <dt className="text-muted">Lanes</dt>
              <dd className="tabular-nums">{plan.lanes}</dd>
            </>
          )}
        </dl>
      )}
      {free !== undefined && !nothing && (
        <div>
          <div
            className="h-2 overflow-hidden rounded-full bg-line"
            role="img"
            aria-label={`${formatBytes(plan.totalBytes)} of ${formatBytes(free)} free`}
          >
            <div
              className="brand-bg h-full rounded-full transition-[width] duration-500"
              style={{ width: `${Math.max(2, used * 100)}%` }}
            />
          </div>
          <p className="mt-1 text-[12px] text-muted">{formatBytes(free)} {freeLabel}</p>
        </div>
      )}
      {(plan.tooLargeFiles.length > 0 || skipTooLarge) && (
        <div role="alert" className="flex flex-col gap-2 rounded-md border border-line p-3 text-[13px]">
          <p>The destination uses FAT32, which cannot hold files over 4 GB:</p>
          <ul className="max-h-24 overflow-auto text-muted">
            {plan.tooLargeFiles.slice(0, 50).map((path) => (
              <li key={path} className="truncate">
                {path}
              </li>
            ))}
          </ul>
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={skipTooLarge} onChange={(e) => onSkipTooLarge(e.target.checked)} /> Skip these files
          </label>
        </div>
      )}
      {plan.renamedCount > 0 && (
        <p className="text-[12px] text-muted">
          {plan.renamedCount === 1 ? "1 name changes" : `${number.format(plan.renamedCount)} names change`} on this PC: Windows does not allow them.
        </p>
      )}
      {plan.skipped.length > 0 && (
        <p className="text-[12px] text-muted">{number.format(plan.skipped.length)} items are skipped (links, or no permission to read).</p>
      )}
    </section>
  );
}
