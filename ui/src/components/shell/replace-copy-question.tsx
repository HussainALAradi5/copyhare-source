import { useShellStore } from "../../stores/shell/shell-store";
import { Button } from "../common/button/button";
import { Expand } from "../common/motion/expand";

/** The first-run question; gone after either answer. The switch in the title bar changes it later. */
export function ReplaceCopyQuestion() {
  const { explorerPaste, changing, setExplorerPaste } = useShellStore();
  return (
    <Expand open={explorerPaste === "notAsked"}>
      <section aria-labelledby="replace-copy-title" className="sheet flex flex-wrap items-center gap-4 rounded-[18px] p-5">
        <div className="min-w-[280px] flex-1">
          <h2 id="replace-copy-title" className="font-display text-xl font-bold">
            Use CopyHare when you copy and paste in Explorer?
          </h2>
          <p className="mt-1 text-muted">
            Copy or cut as always, then paste: CopyHare copies between folders, drives, and your Android device,
            instead of the slow Windows copy window. Ctrl+Z does not undo those. It starts with Windows and waits in the tray. Turn it
            off any time at the top of this window.
          </p>
        </div>
        <div className="flex gap-3">
          <Button onClick={() => void setExplorerPaste(false)} disabled={changing}>
            Not now
          </Button>
          <Button variant="solid" onClick={() => void setExplorerPaste(true)} working={changing}>
            Use CopyHare
          </Button>
        </div>
      </section>
    </Expand>
  );
}
