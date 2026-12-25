import type { SpeedShare } from "../../utilities/copy-window/together";

/** Which copy gets how much of the speed now, each in its lane's colour. */
export function SharesBar({ shares }: { shares: SpeedShare[] }) {
  const words = shares.map((share) => `${share.name} ${Math.round(share.part * 100)}%`).join(", ");
  return (
    <div
      role="img"
      aria-label={shares.length > 0 ? `Speed: ${words}` : "Speed: nothing is moving"}
      title={words || undefined}
      className="mb-1 mt-1.5 flex h-1.5 shrink-0 gap-0.5 overflow-hidden rounded-full bg-line"
    >
      {shares.map((share) => (
        <span
          key={share.jobId}
          className="h-full min-w-0 basis-0 transition-[flex-grow] duration-500 motion-reduce:transition-none"
          style={{ flexGrow: share.part, background: `var(--hd-copy-${share.color})` }}
        />
      ))}
    </div>
  );
}
