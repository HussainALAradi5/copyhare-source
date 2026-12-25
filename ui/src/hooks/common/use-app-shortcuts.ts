import { useEffect } from "react";
import { useNavigate } from "react-router";
import { useHelpStore } from "../../stores/common/help-store";
import { useTransfersStore } from "../../stores/transfers/transfers-store";

/** The shortcuts that work on every page: Ctrl+N, Ctrl+comma, and F1. */
export function useAppShortcuts(): void {
  const navigate = useNavigate();
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const act = () => {
        if (event.key === "F1") return () => useHelpStore.getState().show();
        if (!event.ctrlKey || event.shiftKey || event.altKey) return;
        if (event.key === ",") return () => void navigate("/settings");
        if (event.key.toLowerCase() === "n" && !useTransfersStore.getState().sheet) return () => useTransfersStore.getState().openSheet({ sources: [] });
      };
      const action = act();
      // A dialog keeps the keyboard until it is answered.
      if (!action || document.querySelector("[role=dialog], [role=alertdialog]")) return;
      event.preventDefault();
      action();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate]);
}
