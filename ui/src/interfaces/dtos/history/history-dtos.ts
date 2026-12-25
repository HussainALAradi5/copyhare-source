import type { TransferJobDto } from "../transfers/transfer-dtos";

/** What history commands take and return (copyhare-docs: core/services/history/history.md#commands). */
export type HistoryResult = "all" | "finished" | "problems" | "cancelled";

export interface HistoryQueryDto {
  page?: number;
  pageSize?: number;
  search?: string;
  result?: HistoryResult;
}

export interface HistoryItemDto extends TransferJobDto {
  durationMs: number;
  averageSpeed: number;
}

export type ReportFormat = "markdown" | "json";
