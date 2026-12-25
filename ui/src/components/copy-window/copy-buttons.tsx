import { Fragment } from "react";
import type { Copy } from "../../hooks/copy-window/use-copy";
import { keepWord, nothingToCopy } from "../../utilities/transfers/already-there";
import { Button } from "../common/button/button";

const SMALL = "h-8! px-3.5!";

export interface CopyButtonsProps {
  copy: Copy;
  onLeave: () => void;
  /** Shows "Open in CopyHare" while running too. */
  detailed?: boolean;
  /** Puts the focus on the main button: only for a copy alone in the window. */
  focus?: boolean;
}

/** The buttons of one copy, for what it is doing or asking now. */
export function CopyButtons({ copy, onLeave, detailed = false, focus = false }: CopyButtonsProps) {
  const { paste, job, view, asking, setAsking, toPc, running } = copy;
  if (!paste || !view) return null;
  const phase = view.phase;
  const nothing = nothingToCopy(paste.plan, paste.mode);
  // Keys keep React from reusing a button for another action, which would keep its focus too.
  return asking === "cancel" ? (
    <Fragment key="cancel">
      <Button className={SMALL} onClick={copy.cancelNow}>Cancel it</Button>
      <Button className={SMALL} variant="solid" autoFocus onClick={() => setAsking(null)}>{paste.mode === "move" ? "Keep moving" : "Keep copying"}</Button>
    </Fragment>
  ) : asking === "replace" ? (
    <Fragment key="replace">
      <Button className={SMALL} variant="solid" autoFocus onClick={() => setAsking(null)}>Go back</Button>
      <Button className={SMALL} variant="danger" onClick={() => copy.answer("replace")}>{toPc ? "Replace" : "Delete and replace"}</Button>
    </Fragment>
  ) : phase === "conflict" ? (
    <Fragment key="conflict">
      {!nothing && <Button className={SMALL} onClick={copy.cancel}>Cancel</Button>}
      <Button className={SMALL} onClick={() => setAsking("replace")}>Replace</Button>
      <Button className={SMALL} onClick={() => copy.answer("keepBoth")}>Keep both</Button>
      <Button className={SMALL} variant="solid" autoFocus={focus} onClick={() => (nothing ? copy.cancel() : copy.answer("resume"))}>{keepWord(paste.plan, paste.mode)}</Button>
    </Fragment>
  ) : phase === "noSpace" || phase === "tooLarge" ? (
    <Fragment key="space">
      <Button className={SMALL} onClick={copy.cancel}>Cancel</Button>
      <Button className={SMALL} variant="solid" autoFocus={focus} onClick={copy.chooseWhatFits}>Choose what fits</Button>
    </Fragment>
  ) : running ? (
    <Fragment key="running">
      {detailed && job && <Button className={SMALL} onClick={copy.openMain}>Open in CopyHare</Button>}
      <Button className={SMALL} onClick={copy.cancel}>Cancel</Button>
      {view.pause && job && (
        <Button className={SMALL} variant="solid" onClick={() => copy.pause(view.pause === "now")}>{view.pause === "now" ? "Pause now" : "Pause"}</Button>
      )}
      {phase === "paused" && job && <Button className={SMALL} variant="solid" autoFocus={focus} onClick={copy.resume}>Resume</Button>}
    </Fragment>
  ) : (
    <Fragment key="ended">
      {phase !== "cancelled" && <Button className={SMALL} onClick={copy.openMain}>Open in CopyHare</Button>}
      {toPc && (phase === "done" || phase === "notes") && <Button className={SMALL} onClick={copy.openFolder}>Open folder</Button>}
      {phase === "failed" && <Button className={SMALL} variant="solid" autoFocus={focus} onClick={() => (job ? copy.resume() : copy.answer("resume"))}>Retry</Button>}
      {phase !== "failed" && <Button className={SMALL} variant="solid" autoFocus={focus} onClick={onLeave}>Close</Button>}
    </Fragment>
  );
}
