import { create } from "zustand";
import type { AppInfoDto } from "../../interfaces/dtos/common/app-info-dto";
import type { HealthDto } from "../../interfaces/dtos/common/health-dto";
import { toAppError, type AppError } from "../../services/common/app-error";
import { appService } from "../../services/common/app-service";

interface AppStatusState {
  info: AppInfoDto | null;
  health: HealthDto | null;
  error: AppError | null;
  loading: boolean;
  refresh: () => Promise<void>;
}

/** App facts and health, loaded at start and on demand (the status bar shows them). */
export const useAppStore = create<AppStatusState>((set) => ({
  info: null,
  health: null,
  error: null,
  loading: false,
  refresh: async () => {
    set({ loading: true });
    try {
      const [info, health] = await Promise.all([appService.getAppInfo(), appService.checkHealth()]);
      set({ info, health, error: null, loading: false });
    } catch (reason) {
      set({ error: toAppError(reason), loading: false });
    }
  },
}));
