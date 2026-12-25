import { COMMANDS } from "../../config/commands";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import type { ExplorerPasteDto, OpenRequestDto, PasteDto } from "../../interfaces/dtos/shell/shell-dtos";
import type { ConflictPolicy } from "../../interfaces/enums/transfers/transfer-enums";
import { call } from "../common/command-client";

const S = COMMANDS.shell;

export const shellService = {
  getExplorerPaste: () => call<ExplorerPasteDto>(S.getExplorerPaste),
  setExplorerPaste: (on: boolean) => call<ExplorerPasteDto>(S.setExplorerPaste, { on }),
  pasteFromClipboard: (target: LocationDto) => call<PasteDto>(S.pasteFromClipboard, { target }),
  sendFiles: (sources: string[], target: LocationDto) => call<PasteDto>(S.sendFiles, { sources, target }),
  copyToClipboard: (sources: LocationDto[]) => call<void>(S.copyToClipboard, { sources }),
  takeOpenRequest: () => call<OpenRequestDto | null>(S.takeOpenRequest),
  listPastes: () => call<PasteDto[]>(S.listPastes),
  getPaste: (id: string) => call<PasteDto>(S.getPaste, { id }),
  answerPaste: (id: string, policy: ConflictPolicy) => call<PasteDto>(S.answerPaste, { id, policy }),
  closePaste: (id: string) => call<void>(S.closePaste, { id }),
  /** The main window goes on with the paste's files and target, to choose what fits. */
  chooseForPaste: (id: string) => call<void>(S.chooseForPaste, { id }),
  openPasteFolder: (id: string) => call<void>(S.openPasteFolder, { id }),
  /** `lanes` for several copies: how many, and how many of them show a row of buttons. */
  resizeCopyWindow: (detailed: boolean, pixelRatio: number, lanes?: { count: number; asking: number }) => call<void>(S.resizeCopyWindow, { detailed, pixelRatio, lanes }),
  openMainWindow: (transferId?: string) => call<void>(S.openMainWindow, { transferId }),
};
