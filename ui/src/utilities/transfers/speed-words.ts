/** `10 MB/s`, or "No limit" for 0. */
export const limitWords = (limit: number) => (limit > 0 ? `${limit / 1_000_000} MB/s` : "No limit");
