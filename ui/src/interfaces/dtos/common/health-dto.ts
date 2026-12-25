export interface CheckDto {
  ok: boolean;
  code?: string;
}

export interface AdbCheckDto extends CheckDto {
  version?: string;
}

export interface HealthDto {
  database: CheckDto;
  adb: AdbCheckDto;
  dataDir: CheckDto;
}
