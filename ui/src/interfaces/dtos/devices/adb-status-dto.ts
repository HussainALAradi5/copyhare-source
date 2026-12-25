export type AdbSource = "own" | "sdk" | "path" | "user" | "none";
export type AdbServerState = "running" | "stopped" | "conflict";

export interface AdbStatusDto {
  ready: boolean;
  /** Finding or downloading ADB right now. */
  installing: boolean;
  path?: string;
  version?: string;
  source: AdbSource;
  serverState: AdbServerState;
  errorCode?: string;
}
