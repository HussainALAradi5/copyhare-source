import { useEffect, useMemo, useState } from "react";
import { useNavigate } from "react-router";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import type { LibraryPresetDto, NewTransferDto, TransferPlanDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import type { ConflictPolicy, TransferMode, VerifyMode } from "../../interfaces/enums/transfers/transfer-enums";
import { toAppError, type AppError } from "../../services/common/app-error";
import { confirm, messageFor, notify } from "../../services/feedback";
import { transferService } from "../../services/transfers/transfer-service";
import { rememberDestination } from "../../utilities/transfers/last-destination";
import { proposal, sumUp } from "../../utilities/transfers/what-fits";
import { useTransfersStore } from "../../stores/transfers/transfers-store";

/** Waits this long after a change before planning again (new-transfer page). */
const PLAN_DELAY_MS = 300;

export interface TransferOptions {
  mode: TransferMode;
  policy?: ConflictPolicy;
  /** Left out, the settings decide. */
  verifyMode?: VerifyMode;
  lanes?: number;
  exclude: string[];
  skipTooLarge: boolean;
  presetId?: string;
}

export const DEFAULT_OPTIONS: TransferOptions = { mode: "copy", exclude: [], skipTooLarge: false };

/** The new transfer sheet: plans 300 ms after each change, asks about an existing folder, starts. */
export function useNewTransfer(initialSources: LocationDto[], initialDestination?: LocationDto, mode: TransferMode = "copy") {
  const navigate = useNavigate();
  const closeSheet = useTransfersStore((s) => s.closeSheet);
  const [sources, setSources] = useState(initialSources);
  const [destination, setDestination] = useState<LocationDto | undefined>(initialDestination);
  const [options, setOptions] = useState<TransferOptions>({ ...DEFAULT_OPTIONS, mode });
  const [result, setResult] = useState<{ key: string; plan: TransferPlanDto | null; error: AppError | null }>({
    key: "",
    plan: null,
    error: null,
  });
  const [starting, setStarting] = useState(false);
  /** Raised to plan again with the same inputs (the plan expired). */
  const [replan, setReplan] = useState(0);
  /** The ticks of a copy that does not fit; without them, what the core proposes. */
  const [ticks, setTicks] = useState<{ planId: string; chosen: ReadonlySet<string> } | null>(null);
  const [startError, setStartError] = useState<AppError | null>(null);
  const [saved, setSaved] = useState<{ deviceId?: string; presets: LibraryPresetDto[]; round: number }>({ presets: [], round: 0 });

  const update = (change: Partial<TransferOptions>) => {
    setStartError(null);
    setOptions((current) => {
      const next = { ...current, ...change };
      // A move cannot skip files that differ.
      if (next.mode === "move" && next.policy === "skip") next.policy = "resume";
      return next;
    });
  };

  // Everything the plan depends on, so a result is shown only for the inputs it was made from.
  const ready = sources.length > 0 && !!destination;
  const requestKey = ready ? JSON.stringify({ sources, destination, options, replan }) : "";
  useEffect(() => {
    if (!requestKey) return;
    const timer = window.setTimeout(() => {
      const dto = JSON.parse(requestKey) as { sources: LocationDto[]; destination: LocationDto; options: TransferOptions };
      const request: NewTransferDto = { sources: dto.sources, destination: dto.destination, ...dto.options };
      transferService.plan(request).then(
        (plan) => setResult({ key: requestKey, plan, error: null }),
        (reason) => setResult({ key: requestKey, plan: null, error: toAppError(reason) }),
      );
    }, PLAN_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [requestKey]);
  const current = result.key === requestKey && ready;
  const plan = current ? result.plan : null;
  const planning = ready && !current;
  const error = startError ?? (current ? result.error : null);

  const deviceId = destination?.kind === "device" ? destination.deviceId : undefined;
  useEffect(() => {
    if (!deviceId) return;
    transferService.listPresets(deviceId).then(
      (presets) => setSaved((s) => ({ ...s, deviceId, presets })),
      () => setSaved((s) => ({ ...s, deviceId, presets: [] })),
    );
  }, [deviceId, saved.round]);
  const presets = deviceId && saved.deviceId === deviceId ? saved.presets : [];
  const reloadPresets = () => setSaved((s) => ({ ...s, round: s.round + 1 }));
  /** Saves presets, says what happened, and shows the list again. */
  const changePresets = async (change: () => Promise<unknown>, done: string) => {
    try {
      await change();
      notify("success", done);
      reloadPresets();
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
    }
  };

  const fit = plan?.whatFits;
  const chosen = useMemo(() => (ticks && ticks.planId === plan?.planId ? ticks.chosen : fit ? proposal(fit) : new Set<string>()), [ticks, plan, fit]);
  const choice = useMemo(() => fit && sumUp(fit, chosen), [fit, chosen]);

  /** Plans again without what is not ticked. `null` when it does not fit any more: then the new plan is shown. */
  const planWhatFits = async (full: TransferPlanDto): Promise<TransferPlanDto | null> => {
    if (!choice || !destination) return full;
    const smaller = await transferService.plan({
      sources,
      destination,
      ...options,
      exclude: [...options.exclude, ...choice.leftOut.map((item) => item.path)],
      skipTooLarge: options.skipTooLarge || full.tooLargeFiles.length > 0,
    });
    if (smaller.shortfallBytes === 0) return smaller;
    setReplan((n) => n + 1);
    notify("info", "The free space has changed. Look at the list again.");
    return null;
  };

  const start = async () => {
    if (!plan) return;
    setStarting(true);
    setStartError(null);
    try {
      const fitting = await planWhatFits(plan);
      if (!fitting) return;
      const job = await transferService.start(fitting.planId);
      if (destination) rememberDestination(destination);
      closeSheet();
      void navigate(`/transfers/${job.id}`);
    } catch (reason) {
      const failure = toAppError(reason);
      const existing = (failure.details as { id?: string } | undefined)?.id;
      if (failure.code === "TRANSFER_ALREADY_QUEUED" && existing) {
        closeSheet();
        void navigate(`/transfers/${existing}`);
      } else if (failure.code === "PLAN_NOT_FOUND") {
        setReplan((n) => n + 1);
      } else {
        setStartError(failure);
      }
      notify("info", messageFor(failure));
    } finally {
      setStarting(false);
    }
  };

  const savePreset = async (label: string) => {
    if (!deviceId || !destination) return;
    const preset = { deviceId, label, destinationPath: destination.path, contentHint: "other" as const };
    await changePresets(() => transferService.savePreset(preset), `Saved "${label}" for this device.`);
  };

  const renamePreset = ({ id, deviceId, destinationPath, contentHint, policy }: LibraryPresetDto, label: string) =>
    changePresets(() => transferService.savePreset({ id, deviceId, label, destinationPath, contentHint, policy }), `Renamed to "${label}".`);

  const deletePreset = async (preset: LibraryPresetDto) => {
    const ok = await confirm({
      title: `Delete the preset ${preset.label}?`,
      message: "Only the shortcut goes. The folder on the device and its files stay.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    await changePresets(() => transferService.deletePreset(preset.id), `Deleted "${preset.label}".`);
    if (options.presetId === preset.id) update({ presetId: undefined });
  };

  const applyPreset = (preset: LibraryPresetDto) => {
    setDestination({ kind: "device", deviceId: preset.deviceId, path: preset.destinationPath });
    update({ presetId: preset.id, ...(preset.policy ? { policy: preset.policy } : {}) });
  };

  return {
    sources,
    setSources,
    destination,
    setDestination,
    options,
    update,
    plan,
    planning,
    starting,
    error,
    presets,
    start,
    savePreset,
    renamePreset,
    deletePreset,
    applyPreset,
    chosen,
    choice,
    choose: (paths: ReadonlySet<string>) => plan && setTicks({ planId: plan.planId, chosen: paths }),
    planAgain: () => setReplan((n) => n + 1),
  };
}

export type NewTransferState = ReturnType<typeof useNewTransfer>;
