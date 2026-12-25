import type { Bottleneck } from "../../interfaces/enums/transfers/transfer-enums";
import { bottleneckWords } from "../../utilities/transfers/transfer-words";
import { AppIcon } from "../common/icon/app-icon";

export interface BottleneckHintProps {
  bottleneck: Bottleneck;
}

/** One plain sentence for what limits the speed right now. */
export function BottleneckHint({ bottleneck }: BottleneckHintProps) {
  const words = bottleneckWords(bottleneck);
  if (!words) return null;
  return (
    <p className="flex items-center gap-2 text-[13px] text-muted">
      <AppIcon name="info" size={16} /> {words}
    </p>
  );
}
