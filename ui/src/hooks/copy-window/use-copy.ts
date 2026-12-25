import { useCallback, useEffect, useRef, useState } from "react";
import type { ConflictPolicy } from "../../interfaces/enums/transfers/transfer-enums";
import { messageFor } from "../../services/feedback/messages";
import { shellService } from "../../services/shell/shell-service";
import { transferService } from "../../services/transfers/transfer-service";
import { announce } from "../../stores/common/announcer-store";
import { copyView } from "../../utilities/copy-window/copy-view";
import { isToPc, placeWords } from "../../utilities/transfers/ends";
import { sourcesName } from "../../utilities/transfers/transfer-words";
import { useCopyWindow } from "./use-copy-window";

export type Asking = "cancel" | "replace" | null;
const RUNNING = ["running", "waiting", "paused", "queued", "preparing"];

export interface UseCopyOptions {
  /** This copy is done with: it leaves the window. */
  onLeave: () => void;
  /** The pointer is over it: it does not leave by itself. */
  hovered: boolean;
  /** One of several: says its name, and not every tenth part. */
  among?: boolean;
}

/** One copy: what it shows, its questions, and everything its buttons do. */
export function useCopy(pasteId: string, { onLeave, hovered, among = false }: UseCopyOptions) {
  const { paste, job, progress, report, samples, error, act } = useCopyWindow(pasteId);
  const [asking, setAsking] = useState<Asking>(null);
  const view = paste ? copyView(paste, job, progress, report) : null;
  const phase = view?.phase;
  const running = phase !== undefined && RUNNING.includes(phase);
  const name = paste ? sourcesName(paste.sources) : "";

  const closesIn = view?.closesIn;
  const leave = useRef(onLeave);
  useEffect(() => {
    leave.current = onLeave;
  });
  useEffect(() => {
    if (closesIn === undefined || hovered) return;
    const timer = window.setTimeout(() => leave.current(), closesIn * 1000);
    return () => window.clearTimeout(timer);
  }, [closesIn, hovered]);

  // Says every change of state and, for a copy alone, every tenth part; never more often.
  const tenth = view && !among && phase === "running" ? Math.floor(view.done * 10) : 0;
  const spoken = useRef("");
  useEffect(() => {
    if (!view) return;
    const key = `${view.phase}-${tenth}`;
    if (spoken.current === key) return;
    spoken.current = key;
    announce(`${among ? `${name}: ` : ""}${view.headline}. ${view.detail}`);
  }, [view, tenth, among, name]);

  const cancel = useCallback(() => {
    if (!paste) return leave.current();
    if (paste.state !== "started") return void act(async () => (await shellService.closePaste(paste.id), leave.current()));
    setAsking("cancel");
  }, [paste, act]);

  const jobId = job?.id;
  const place = paste ? placeWords(paste, paste.deviceName) : "";
  const toPc = paste ? isToPc(paste.destination) : false;
  const question =
    asking === "cancel"
      ? { headline: paste?.mode === "move" ? "Cancel this move?" : "Cancel this copy?", detail: `Files already ${place} stay there` }
      : asking === "replace"
        ? paste?.plan?.replaceRemoves === false
          ? { headline: `Replace the files ${place}?`, detail: "The old ones are gone for good. Files with other names stay." }
          : toPc
          ? { headline: `Replace ${name} ${place}?`, detail: "What is there now goes to the Recycle Bin first" }
          : { headline: `Delete ${name} on ${paste?.deviceName} first?`, detail: "The copy on the device is deleted for good, then sent again" }
        : null;

  return {
    paste,
    job,
    progress,
    report,
    samples,
    error,
    view,
    running,
    name,
    toPc,
    asking,
    setAsking,
    question,
    words: question ?? { headline: view?.headline ?? "", detail: error ? messageFor(error) : (view?.detail ?? "") },
    cancel,
    cancelNow: () => (setAsking(null), jobId && void act(() => transferService.cancel(jobId))),
    pause: (now: boolean) => jobId && void act(() => transferService.pause(jobId, now)),
    goFirst: (first: boolean) => jobId && void act(() => transferService.setFirst(jobId, first)),
    setLimit: (limit: number) => jobId && void act(() => transferService.setSpeedLimit(jobId, limit)),
    resume: () => jobId && void act(() => transferService.resume(jobId)),
    answer: (policy: ConflictPolicy) => {
      setAsking(null);
      void act(() => shellService.answerPaste(pasteId, policy));
    },
    openMain: () => void act(async () => (await shellService.openMainWindow(jobId), leave.current())),
    chooseWhatFits: () => void act(async () => (await shellService.chooseForPaste(pasteId), leave.current())),
    openFolder: () => void act(async () => (await shellService.openPasteFolder(pasteId), leave.current())),
  };
}

export type Copy = ReturnType<typeof useCopy>;
