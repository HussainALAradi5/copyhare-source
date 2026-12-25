import { messageFor } from "../../services/feedback";
import { useShellStore } from "../../stores/shell/shell-store";
import { Switch } from "../common/form/switch";

/** "Replace Windows copy", on or off: in the title bar, and `bare` in Settings. The tray menu has the same switch. */
export function ReplaceCopySwitch({ bare = false }: { bare?: boolean }) {
  const { explorerPaste, explorerPasteError, changing, setExplorerPaste } = useShellStore();
  if (explorerPaste === null) return null;
  const on = explorerPaste === "on";
  const off = explorerPasteError ? messageFor({ code: explorerPasteError }) : "Replace Windows copy is off: Windows does the copying in Explorer";
  return (
    <Switch
      // The smallest window has no room for the words; the tooltip says them.
      wideLabel={!bare}
      label="Replace Windows copy"
      checked={on}
      disabled={changing}
      onChange={(next) => void setExplorerPaste(next)}
      title={on ? "Replace Windows copy is on: CopyHare does every copy and paste it can in Explorer (without Ctrl+Z)" : off}
    />
  );
}
