import { AnimatePresence } from "motion/react";
import { useCallback, useEffect, useState } from "react";
import { useSpaceKey } from "../../hooks/common/use-space-key";
import { usePixelRatio } from "../../hooks/copy-window/use-pixel-ratio";
import { useTaskbarProgress } from "../../hooks/copy-window/use-taskbar-progress";
import { shellService } from "../../services/shell/shell-service";
import { transferService } from "../../services/transfers/transfer-service";
import { laneColor, together, type LaneState } from "../../utilities/copy-window/together";
import { Button } from "../common/button/button";
import { CopyLane } from "./copy-lane";
import { SharesBar } from "./shares-bar";
import { WindowHeader } from "./window-header";

export interface CopyDeckProps {
  /** The pastes, oldest first. */
  ids: string[];
  /** Which colour each paste has kept since it came. */
  colorIndex: (id: string) => number;
  onLeave: (id: string) => void;
  onOpen: (id: string) => void;
}

/** Several copies in one window, a lane for each, and a line for all of them. */
export function CopyDeck({ ids, colorIndex, onLeave, onOpen }: CopyDeckProps) {
  const [states, setStates] = useState<Record<string, LaneState>>({});
  const onState = useCallback((id: string, state: LaneState) => setStates((all) => ({ ...all, [id]: state })), []);
  const lanes = ids.flatMap((id) => states[id] ?? []);
  const all = together(lanes);
  const pixelRatio = usePixelRatio();
  const asking = lanes.filter((lane) => lane.asking).length;
  useTaskbarProgress(all.done, all.running, all.moving);

  useEffect(() => {
    void shellService.resizeCopyWindow(false, pixelRatio, { count: ids.length, asking }).catch(() => undefined);
  }, [ids.length, asking, pixelRatio]);

  // In order, one after the other; one that ended meanwhile is refused, and the others still follow.
  const act = async () => {
    for (const id of all.jobIds) await (all.all === "pause" ? transferService.pause(id) : transferService.resume(id)).catch(() => undefined);
  };
  useSpaceKey(all.all ? () => void act() : undefined);

  return (
    <div className="flex h-full flex-col">
      <WindowHeader running={all.running}>{ids.length} copies <b className="text-teal-text">{all.target}</b></WindowHeader>
      <ul className="flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden pr-1">
        <AnimatePresence>
          {ids.map((id) => (
            <CopyLane key={id} pasteId={id} color={laneColor(colorIndex(id))} several={all.several} onState={onState} onLeave={onLeave} onOpen={onOpen} />
          ))}
        </AnimatePresence>
      </ul>
      <SharesBar shares={all.shares} />
      <footer className="flex h-10 shrink-0 items-end gap-2">
        <p className="min-w-0 flex-1 truncate pb-1.5 text-[12.5px] text-muted tabular-nums">{all.words}</p>
        {all.changed && <Button className="h-8! shrink-0 px-3.5!" onClick={() => void transferService.setEqualSpeed().catch(() => undefined)}>Equal speed</Button>}
        {all.all && <Button className="h-8! shrink-0 px-3.5!" variant="solid" onClick={() => void act()}>{all.all === "pause" ? "Pause all" : "Resume all"}</Button>}
      </footer>
    </div>
  );
}
