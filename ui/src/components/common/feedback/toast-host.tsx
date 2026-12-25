import { Toaster } from "sonner";
import { useTheme } from "../../../services/theme/theme-service";

/** Where `notify` toasts appear: sheet cards, up to three, bottom left so they never cover a side sheet's buttons. */
export function ToastHost() {
  const theme = useTheme();
  return (
    <Toaster
      position="bottom-left"
      theme={theme}
      visibleToasts={3}
      closeButton
      offset={44}
      toastOptions={{
        classNames: {
          toast: "sheet !rounded-[14px] !border-line !bg-glass !text-text !font-sans",
          description: "!text-muted",
          actionButton: "!brand-bg",
        },
      }}
    />
  );
}
