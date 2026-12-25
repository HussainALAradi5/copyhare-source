/** A failed command: the core's stable `code`, a developer message, and optional details. */
export class AppError extends Error {
  readonly code: string;
  readonly details?: unknown;

  constructor(code: string, message: string, details?: unknown) {
    super(message);
    this.name = "AppError";
    this.code = code;
    this.details = details;
  }
}

/** Turns anything a command rejected with into an `AppError`; unknown shapes become `INTERNAL_ERROR`. */
export function toAppError(reason: unknown): AppError {
  if (reason instanceof AppError) return reason;
  if (typeof reason === "object" && reason !== null) {
    const { code, message, details } = reason as Record<string, unknown>;
    if (typeof code === "string" && typeof message === "string") return new AppError(code, message, details);
  }
  const text = reason instanceof Error ? reason.message : String(reason);
  return new AppError("INTERNAL_ERROR", text);
}
