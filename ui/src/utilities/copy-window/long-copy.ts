const TEN_MINUTES = 600;
export const HOUR = 3600;

/** What to do with a long wait, in words; nothing for a short one. */
export function longCopyWords(secondsLeft?: number): string | null {
  if (!secondsLeft || secondsLeft <= TEN_MINUTES) return null;
  return secondsLeft > HOUR ? "a good time for a break" : "time for a coffee";
}
