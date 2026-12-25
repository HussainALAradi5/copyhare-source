import { useState } from "react";
import { useFolderSizes } from "../../hooks/browse/use-folder-sizes";
import type { SizedEntryDto } from "../../interfaces/dtos/browse/browse-dtos";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import { messageFor } from "../../services/feedback";
import { deleteEntries } from "../../services/browse/delete-entries";
import { formatBytes } from "../../utilities/common/format-bytes";
import { Button } from "../common/button/button";
import { Skeleton } from "../common/feedback/skeleton";
import { AppIcon } from "../common/icon/app-icon";

export interface SpaceTakenProps {
  /** The drive or storage the copy goes to. */
  root: LocationDto;
  deviceName?: string;
  onBack: () => void;
  /** Something was deleted, so the plan is no longer right. */
  onDeleted: () => void;
}

/** The biggest folders of the target, to look into and delete. */
export function SpaceTaken({ root, deviceName, onBack, onDeleted }: SpaceTakenProps) {
  const [trail, setTrail] = useState([root]);
  const [recycled, setRecycled] = useState(false);
  const at = trail[trail.length - 1]!;
  const { sizes, error, measuring, again } = useFolderSizes(at);
  const biggest = Math.max(1, sizes?.entries[0]?.bytes ?? 1);

  const remove = async (entry: SizedEntryDto) => {
    const result = await deleteEntries([entry.location], `"${entry.name}"`, { deviceName, alwaysAsk: true });
    if (!result?.deleted) return;
    setRecycled(result.recycled);
    again();
    onDeleted();
  };

  return (
    <section aria-label="What takes up space" aria-busy={measuring} className="flex flex-col gap-2 text-[13px]">
      <header className="flex items-center gap-2">
        <Button variant="ghost" label={trail.length > 1 ? "Up one folder" : "Back to what fits"} onClick={() => (trail.length > 1 ? setTrail(trail.slice(0, -1)) : onBack())}>
          <AppIcon name="back" size={16} />
        </Button>
        <h4 className="min-w-0 flex-1 truncate font-semibold" title={at.path}>
          {trail.length > 1 ? at.path : `What takes up space on ${at.path}`}
        </h4>
      </header>
      {measuring && (
        <div role="status" className="flex flex-col gap-2">
          <span className="text-muted">Adding up every folder. This can take a minute.</span>
          <Skeleton className="h-24 w-full rounded-md" />
        </div>
      )}
      {error && <p role="alert" className="text-error">{messageFor(error)}</p>}
      {sizes && (
        <ul className="flex max-h-72 flex-col overflow-y-auto overflow-x-hidden">
          {sizes.entries.length === 0 && <li className="text-muted">Nothing is in here.</li>}
          {sizes.entries.map((entry) => (
            <li key={entry.location.path} className="relative flex h-10 shrink-0 items-center gap-2">
              <span aria-hidden className="absolute inset-y-0.5 left-0 rounded-sm bg-line/60" style={{ width: `${(entry.bytes / biggest) * 100}%` }} />
              <span className="relative flex min-w-0 flex-1 items-center gap-2 pl-2">
                <AppIcon name={entry.isFolder ? "folder" : "file"} size={14} />
                {entry.isFolder ? (
                  <button type="button" className="truncate text-left underline-offset-2 hover:underline" onClick={() => setTrail([...trail, entry.location])}>
                    {entry.name}
                  </button>
                ) : (
                  <span className="truncate">{entry.name}</span>
                )}
              </span>
              <span className="relative tabular-nums text-muted">{formatBytes(entry.bytes)}</span>
              <span className="relative w-10">
                {entry.canDelete && (
                  <Button variant="ghost" label={`Delete ${entry.name}`} onClick={() => void remove(entry)}>
                    <AppIcon name="delete" size={14} />
                  </Button>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
      {sizes && sizes.otherBytes > 0 && <p className="text-muted">Smaller ones together: {formatBytes(sizes.otherBytes)}</p>}
      {sizes?.partial && <p className="text-muted">Some folders could not be read, so their size is missing here.</p>}
      {recycled && <p role="status" className="text-warning">It is in the Recycle Bin now. Empty the bin to get the space.</p>}
    </section>
  );
}
