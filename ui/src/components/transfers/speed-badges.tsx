import { limitWords } from "../../utilities/transfers/speed-words";

export interface SpeedBadgesProps {
  first: boolean;
  /** Bytes per second; 0 for no limit. */
  limit: number;
}

const BADGE = "shrink-0 rounded-full border border-accent/50 bg-accent/10 px-2 text-[11px] font-semibold leading-[18px] text-accent";

/** What the user chose for a copy's speed; nothing when it shares equally. */
export function SpeedBadges({ first, limit }: SpeedBadgesProps) {
  return (
    <>
      {first && <span className={BADGE}>First</span>}
      {limit > 0 && <span className={BADGE}>max {limitWords(limit)}</span>}
    </>
  );
}
