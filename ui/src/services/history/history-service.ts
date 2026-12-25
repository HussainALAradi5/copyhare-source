import { save } from "@tauri-apps/plugin-dialog";
import { COMMANDS } from "../../config/commands";
import type { PageDto } from "../../interfaces/dtos/common/page-dto";
import type { HistoryItemDto, HistoryQueryDto, ReportFormat } from "../../interfaces/dtos/history/history-dtos";
import type { TransferJobDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { baseName } from "../../utilities/transfers/transfer-words";
import { toAppError } from "../common/app-error";
import { call } from "../common/command-client";
import { confirm, messageFor, notify } from "../feedback";

const H = COMMANDS.history;
const STAY = "The copied files stay where they are.";

/** Runs the action; an error is shown. */
async function told(action: () => Promise<unknown>): Promise<boolean> {
  try {
    await action();
    return true;
  } catch (reason) {
    notify("error", messageFor(toAppError(reason)));
    return false;
  }
}

export const historyService = {
  /** How many copies a history of `days` would remove now. */
  countOld: (days: number) => call<number>(H.countOld, { days }),

  list: (query: HistoryQueryDto) => call<PageDto<HistoryItemDto>>(H.list, { query }),

  /** Asks where to save, then writes the report as Markdown or, for a `.json` name, as JSON. */
  saveReport: (job: TransferJobDto) =>
    told(async () => {
      const day = (job.finishedAt ?? job.createdAt).slice(0, 10);
      const path = await save({
        title: "Save report (it holds folder and file names)",
        defaultPath: `${job.code} ${day}.md`,
        filters: [
          { name: "Text report", extensions: ["md"] },
          { name: "For other programs", extensions: ["json"] },
        ],
      });
      if (!path) return;
      const format: ReportFormat = path.toLowerCase().endsWith(".json") ? "json" : "markdown";
      await call<string>(H.saveReport, { id: job.id, format, path });
      notify("success", `Report saved as ${baseName(path)}`);
    }),

  /** True when it was removed. */
  remove: async (job: TransferJobDto, name: string) => {
    const ok = await confirm({
      title: "Remove this copy from history?",
      message: `${name} (${job.code}) and its report leave the list. ${STAY}`,
      confirmLabel: "Remove",
      danger: true,
    });
    return ok && told(() => call<void>(H.remove, { id: job.id }));
  },

  /** True when it was cleared. */
  clear: async () => {
    const ok = await confirm({
      title: "Clear the whole history?",
      message: `Every finished copy and its report leave the list, not only the ones shown now. ${STAY}`,
      confirmLabel: "Clear history",
      danger: true,
    });
    return ok && told(() => call<number>(H.clear));
  },
};
