import type { DeleteResultDto } from "../../interfaces/dtos/browse/browse-dtos";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import { toAppError } from "../common/app-error";
import { confirm, messageFor, notify } from "../feedback";
import { browseService } from "./browse-service";

export interface DeleteOptions {
  deviceName?: string;
  /** Asks also when the items only go to the Recycle Bin. */
  alwaysAsk?: boolean;
  onDeleted?: () => Promise<unknown> | void;
}

/** Deletes items after the question it takes, and says what happened. `null` when nothing was tried. */
export async function deleteEntries(locations: LocationDto[], what: string, options: DeleteOptions = {}): Promise<DeleteResultDto | null> {
  const { deviceName, alwaysAsk = false, onDeleted } = options;
  const send = async (confirmed: boolean) => {
    const result = await browseService.delete(locations, confirmed);
    await onDeleted?.();
    const gone = result.deleted === 1 ? what : `${result.deleted} items`;
    if (result.deleted > 0) notify("success", result.recycled ? `${gone} moved to the Recycle Bin. Restore from there to undo.` : `${gone} deleted.`);
    const first = result.failed[0];
    if (first) notify("error", `${result.failed.length} could not be deleted. ${first.path}: ${messageFor({ code: first.code })}`);
    return result;
  };
  try {
    // Only a device always deletes for good; a drive answers CONFIRMATION_REQUIRED when it has no Recycle Bin.
    const permanent = locations[0]?.kind === "device";
    if (permanent) return (await askToDelete(what, deviceName)) ? await send(true) : null;
    if (alwaysAsk && !(await askToRecycle(what))) return null;
    return await send(false);
  } catch (reason) {
    const error = toAppError(reason);
    if (error.code !== "CONFIRMATION_REQUIRED") {
      notify("error", messageFor(error));
      return null;
    }
  }
  if (!(await askToDelete(what, undefined))) return null;
  try {
    return await send(true);
  } catch (reason) {
    notify("error", messageFor(toAppError(reason)));
    return null;
  }
}

function askToDelete(what: string, deviceName: string | undefined): Promise<boolean> {
  return confirm({
    title: "Delete for good?",
    message: `Delete ${what}${deviceName ? ` from ${deviceName}` : ""}? This cannot be undone.`,
    confirmLabel: "Delete",
    danger: true,
  });
}

function askToRecycle(what: string): Promise<boolean> {
  return confirm({
    title: `Delete ${what}?`,
    message: "It goes to the Recycle Bin if this drive has one. The space is free only after you empty the bin.",
    confirmLabel: "Delete",
    danger: true,
  });
}
