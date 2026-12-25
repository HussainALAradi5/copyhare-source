import * as AlertDialog from "@radix-ui/react-alert-dialog";
import { useConfirmStore } from "../../../services/feedback/confirm";
import { Button } from "../button/button";

/** The dialog `confirm` opens: names the item, Cancel focused first, Esc cancels. */
export function ConfirmDialog() {
  const { request, answer } = useConfirmStore();
  return (
    <AlertDialog.Root open={request !== null} onOpenChange={(open) => !open && answer(false)}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className="fixed inset-0 z-40 bg-black/50 backdrop-blur-sm data-[state=open]:animate-in" />
        <AlertDialog.Content className="sheet fixed left-1/2 top-1/2 z-50 w-[min(440px,90vw)] -translate-x-1/2 -translate-y-1/2 rounded-lg p-6">
          <AlertDialog.Title className="font-display text-2xl font-bold">{request?.title}</AlertDialog.Title>
          <AlertDialog.Description className="mt-2 text-muted">{request?.message}</AlertDialog.Description>
          <div className="mt-6 flex justify-end gap-3">
            <AlertDialog.Cancel asChild>
              <Button autoFocus>{request?.cancelLabel ?? "Cancel"}</Button>
            </AlertDialog.Cancel>
            <AlertDialog.Action asChild>
              <Button variant={request?.danger ? "danger" : "primary"} onClick={() => answer(true)}>
                {request?.confirmLabel}
              </Button>
            </AlertDialog.Action>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
