import { useCallback, useEffect, useState } from "react";
import type { TransferDetailDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { toAppError, type AppError } from "../../services/common/app-error";
import { transferService } from "../../services/transfers/transfer-service";
import { useSpeedSamples } from "./use-speed-samples";
import { useTransfersStore } from "../../stores/transfers/transfers-store";

/** One job: loaded on open, live from progress events, loaded again on every status change. */
export function useTransferDetail(id: string) {
  const [detail, setDetail] = useState<TransferDetailDto | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const progress = useTransfersStore((s) => s.progress[id]);
  const lastStatus = useTransfersStore((s) => s.lastStatus[id]);

  const load = useCallback(() => {
    transferService.get(id).then(
      (result) => {
        setDetail(result);
        setError(null);
      },
      (reason) => setError(toAppError(reason)),
    );
  }, [id]);
  useEffect(load, [load, lastStatus?.status]);

  const live = progress ?? detail?.progress;
  const samples = useSpeedSamples(detail?.samples, live?.sample);
  return { detail, error, progress: live, samples: detail?.report?.speedSamples ?? samples, reload: load };
}
