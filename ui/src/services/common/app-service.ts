import { COMMANDS } from "../../config/commands";
import type { AppInfoDto } from "../../interfaces/dtos/common/app-info-dto";
import type { HealthDto } from "../../interfaces/dtos/common/health-dto";
import type { AppDocument } from "../../interfaces/dtos/updates/update-dtos";
import { call } from "./command-client";

export const appService = {
  getAppInfo: () => call<AppInfoDto>(COMMANDS.app.getAppInfo),
  openDocument: (document: AppDocument) => call<void>(COMMANDS.app.openDocument, { document }),
  checkHealth: () => call<HealthDto>(COMMANDS.app.checkHealth),
  /** Development builds only: fails with `code`, to check error messages end to end. */
  debugFail: (code: string) => call<void>(COMMANDS.app.debugFail, { code }),
};
