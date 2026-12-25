import { useId } from "react";
import type { UpdateDto } from "../../interfaces/dtos/updates/update-dtos";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { useUpdatesStore } from "../../stores/updates/updates-store";
import { isInTheWay } from "../../utilities/settings/update-words";
import { Button } from "../common/button/button";
import { WhatsNew } from "./whats-new";

/** What's new and Update now, in the line of the main window and in About. */
export function UpdateActions({ update }: { update: UpdateDto }) {
  const why = useId();
  const { installing, share, install } = useUpdatesStore();
  const copying = useTransfersStore((s) => s.queue.some((job) => isInTheWay(job.status)));
  const words = !installing ? "Update now" : share === null ? "Downloading…" : `Downloading ${Math.floor(share * 100)}%`;
  return (
    <div className="flex flex-wrap items-center gap-2">
      {copying && !installing && <span id={why} className="text-[13px] text-muted">After the copies are done</span>}
      <WhatsNew update={update} />
      <Button variant="solid" disabled={installing || copying} describedBy={copying && !installing ? why : undefined} onClick={() => void install()}>{words}</Button>
    </div>
  );
}
