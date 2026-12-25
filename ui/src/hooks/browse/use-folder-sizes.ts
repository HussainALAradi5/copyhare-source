import { useEffect, useState } from "react";
import type { FolderSizesDto } from "../../interfaces/dtos/browse/browse-dtos";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import { browseService } from "../../services/browse/browse-service";
import { toAppError, type AppError } from "../../services/common/app-error";

/** Measures a folder, again after `again()`; leaving or changing the folder stops it. */
export function useFolderSizes(location: LocationDto) {
  const [round, setRound] = useState(0);
  const key = JSON.stringify([location, round]);
  const [result, setResult] = useState<{ key: string; sizes?: FolderSizesDto; error?: AppError }>({ key: "" });
  useEffect(() => {
    const id = crypto.randomUUID();
    let live = true;
    const [at] = JSON.parse(key) as [LocationDto, number];
    browseService.measure(at, id).then(
      (sizes) => live && setResult({ key, sizes }),
      (reason: unknown) => live && setResult({ key, error: toAppError(reason) }),
    );
    return () => {
      live = false;
      browseService.stopMeasuring(id).catch(() => undefined);
    };
  }, [key]);
  const done = result.key === key;
  return { sizes: done ? result.sizes : undefined, error: done ? result.error : undefined, measuring: !done, again: () => setRound((n) => n + 1) };
}
