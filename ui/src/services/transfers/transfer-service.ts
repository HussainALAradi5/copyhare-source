import { COMMANDS } from "../../config/commands";
import type {
  LibraryPresetDto,
  NewTransferDto,
  PlanAndStartDto,
  SavePresetDto,
  TransferDetailDto,
  TransferJobDto,
  TransferPlanDto,
} from "../../interfaces/dtos/transfers/transfer-dtos";
import { call } from "../common/command-client";

const T = COMMANDS.transfers;

export const transferService = {
  plan: (dto: NewTransferDto) => call<TransferPlanDto>(T.plan, { dto }),
  start: (planId: string) => call<TransferJobDto>(T.start, { planId }),
  planAndStart: (dto: NewTransferDto) => call<PlanAndStartDto>(T.planAndStart, { dto }),
  resume: (id: string) => call<TransferJobDto>(T.resume, { id }),
  /** Ends the current files first; `now` cuts them off. */
  pause: (id: string, now = false) => call<TransferJobDto>(T.pause, { id, now }),
  /** Gets most of its device's speed; the one that went first before shares again. */
  setFirst: (id: string, first: boolean) => call<TransferJobDto>(T.setFirst, { id, first }),
  /** Bytes per second; 0 for no limit. */
  setSpeedLimit: (id: string, limit: number) => call<TransferJobDto>(T.setSpeedLimit, { id, limit }),
  setEqualSpeed: () => call<void>(T.setEqualSpeed),
  cancel: (id: string) => call<TransferJobDto>(T.cancel, { id }),
  queue: () => call<TransferJobDto[]>(T.queue),
  get: (id: string) => call<TransferDetailDto>(T.get, { id }),
  listPresets: (deviceId: string) => call<LibraryPresetDto[]>(T.listPresets, { deviceId }),
  savePreset: (dto: SavePresetDto) => call<LibraryPresetDto>(T.savePreset, { dto }),
  deletePreset: (id: string) => call<void>(T.deletePreset, { id }),
};
