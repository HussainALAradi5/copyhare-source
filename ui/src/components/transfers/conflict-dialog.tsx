import * as AlertDialog from "@radix-ui/react-alert-dialog";
import type { ConflictPolicy, TransferMode } from "../../interfaces/enums/transfers/transfer-enums";
import type { TransferPlanDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { keepWord, keepWords, nothingToCopy } from "../../utilities/transfers/already-there";
import { Button } from "../common/button/button";

export interface ConflictDialogProps {
  open: boolean;
  folder: string;
  /** Where it is already: "on AYN Thor", "in Downloads". */
  place: string;
  /** The copies are on this PC, so Replace can use the Recycle Bin. */
  toPc: boolean;
  mode: TransferMode;
  plan?: TransferPlanDto;
  onChoose: (policy: ConflictPolicy) => void;
  onCancel: () => void;
}

/** "{folder} is already on {device}" (or in a PC folder): keeping what is there comes first and focused; Replace asks again in the caller. */
export function ConflictDialog({ open, folder, place, toPc, mode, plan, onChoose, onCancel }: ConflictDialogProps) {
  return (
    <AlertDialog.Root open={open} onOpenChange={(next) => !next && onCancel()}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className="fixed inset-0 z-[60] bg-black/50 backdrop-blur-sm" />
        <AlertDialog.Content className="sheet fixed left-1/2 top-1/2 z-[70] w-[min(480px,92vw)] -translate-x-1/2 -translate-y-1/2 rounded-lg p-6">
          <AlertDialog.Title className="font-display text-2xl font-bold">
            {folder} is already {place}
          </AlertDialog.Title>
          <AlertDialog.Description className="mt-2 text-muted">
            {keepWords(plan, mode)}
          </AlertDialog.Description>
          <div className="mt-6 flex flex-col gap-2">
            <Button variant="primary" autoFocus onClick={() => (nothingToCopy(plan, mode) ? onCancel() : onChoose("resume"))}>
              {nothingToCopy(plan, mode) ? keepWord(plan, mode) : `${keepWord(plan, mode)}: copy only what is missing`}
            </Button>
            <Button onClick={() => onChoose("keepBoth")}>Keep both: copy under a new name</Button>
            <Button variant="danger" onClick={() => onChoose("replace")}>
              {plan?.replaceRemoves === false ? "Replace: copy every file again over the old one" : toPc ? "Replace: the old one goes to the Recycle Bin" : "Replace the folder on the device"}
            </Button>
            <AlertDialog.Cancel asChild>
              <Button variant="ghost">Cancel</Button>
            </AlertDialog.Cancel>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
