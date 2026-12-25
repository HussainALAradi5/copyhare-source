import * as AlertDialog from "@radix-ui/react-alert-dialog";
import type { ReactNode } from "react";
import { Button } from "../button/button";

export interface InfoDialogProps {
  open: boolean;
  onClose: () => void;
  title: string;
  /** One sentence under the title. */
  text: string;
  children: ReactNode;
}

/** Something to read over the page; Esc and Close close it. */
export function InfoDialog({ open, onClose, title, text, children }: InfoDialogProps) {
  return (
    <AlertDialog.Root open={open} onOpenChange={(now) => !now && onClose()}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className="fixed inset-0 z-40 bg-black/50" onClick={onClose} />
        <AlertDialog.Content role="dialog" className="sheet fixed left-1/2 top-1/2 z-50 flex max-h-[85vh] w-[min(520px,92vw)] -translate-x-1/2 -translate-y-1/2 flex-col gap-4 rounded-lg p-6">
          <div>
            <AlertDialog.Title className="font-display text-2xl font-bold">{title}</AlertDialog.Title>
            <AlertDialog.Description className="mt-1 text-[13px] text-muted">{text}</AlertDialog.Description>
          </div>
          <div className="min-h-0 overflow-y-auto pr-1" tabIndex={0} role="group" aria-label={title}>{children}</div>
          <div className="flex justify-end">
            <AlertDialog.Cancel asChild>
              <Button autoFocus>Close</Button>
            </AlertDialog.Cancel>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
