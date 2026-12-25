import type { LaneProgressDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { formatBytes } from "../../utilities/common/format-bytes";

export interface LanesViewProps {
  lanes: LaneProgressDto[];
}

const STATE_WORDS: Record<LaneProgressDto["state"], string> = {
  waiting: "Waiting",
  sending: "Sending",
  checking: "Checking",
  done: "Done",
  stopped: "Stopped",
};

/** One bar per lane; lanes finish at different times. Also a table for screen readers. */
export function LanesView({ lanes }: LanesViewProps) {
  if (lanes.length < 2) return null;
  return (
    <section aria-label="Lanes" className="flex flex-col gap-2">
      <h2 className="eyebrow">Lanes</h2>
      <table className="w-full text-[12px]">
        <caption className="sr-only">Each lane's progress</caption>
        <tbody>
          {lanes.map((lane) => {
            const share = lane.bytes > 0 ? lane.sentBytes / lane.bytes : lane.files > 0 ? lane.sentFiles / lane.files : 1;
            return (
              <tr key={lane.index}>
                <th scope="row" className="w-14 py-1 text-left font-normal text-muted">
                  Lane {lane.index + 1}
                </th>
                <td className="py-1">
                  <div className="h-1.5 overflow-hidden rounded-full bg-line" aria-hidden>
                    <div
                      className={`h-full rounded-full transition-[width] duration-300 ${lane.state === "done" ? "bg-success" : "brand-bg"}`}
                      style={{ width: `${Math.min(100, share * 100)}%` }}
                    />
                  </div>
                </td>
                <td className="w-40 py-1 pl-3 text-right tabular-nums text-muted">
                  {STATE_WORDS[lane.state]} · {formatBytes(lane.sentBytes)}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </section>
  );
}
