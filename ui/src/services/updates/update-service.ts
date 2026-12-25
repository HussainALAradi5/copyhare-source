import { COMMANDS } from "../../config/commands";
import type { UpdateStateDto } from "../../interfaces/dtos/updates/update-dtos";
import { call } from "../common/command-client";

const U = COMMANDS.updates;

export const updateService = {
  state: () => call<UpdateStateDto>(U.state),
  look: () => call<UpdateStateDto>(U.look),
  /** CopyHare ends and opens again, so an answer means that it did not work. */
  install: () => call<void>(U.install),
  closeInstalled: () => call<UpdateStateDto>(U.closeInstalled),
};
