import { open } from "@tauri-apps/plugin-dialog";
import { motion, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router";
import { MOTION } from "../../constants/ui/motion";
import { useNewTransfer } from "../../hooks/transfers/use-new-transfer";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import { isDrive } from "../../interfaces/enums/devices/device-kind";
import type { TransferMode } from "../../interfaces/enums/transfers/transfer-enums";
import { confirm, messageFor } from "../../services/feedback";
import { useDevicesStore } from "../../stores/devices/devices-store";
import { useSettingsStore } from "../../stores/settings/settings-store";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { deviceIdOf, isFromDevice, isToPc, placeWords } from "../../utilities/transfers/ends";
import { baseName } from "../../utilities/transfers/transfer-words";
import { Button } from "../common/button/button";
import { AppIcon } from "../common/icon/app-icon";
import { ConflictDialog } from "./conflict-dialog";
import { AnyDestination, PcDestination } from "./destination-picker";
import { PlanSummary } from "./plan-summary";
import { SpaceTaken } from "./space-taken";
import { WhatFits } from "./what-fits";
import { storageRootOf } from "../../utilities/transfers/what-fits";
import { PresetChips } from "./preset-chips";

export interface NewTransferSheetProps {
  sources: LocationDto[];
  destination?: LocationDto;
  mode?: TransferMode;
}

/** The side sheet: what, where, presets, plan, options, Start (copyhare-docs: ui/pages/transfers/new-transfer.md). */
export function NewTransferSheet({ sources: initialSources, destination: initialDestination, mode }: NewTransferSheetProps) {
  const close = useTransfersStore((s) => s.closeSheet);
  const settings = useSettingsStore((s) => s.settings);
  const allDevices = useDevicesStore((s) => s.devices);
  const devices = allDevices.filter((d) => d.kind === "androidDevice" || d.kind === "emulator");
  const t = useNewTransfer(initialSources, initialDestination, mode);
  const reduced = useReducedMotion();
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => panel.current?.focus(), []);

  const navigate = useNavigate();
  const fromDevice = isFromDevice(t.sources);
  const ends = { sources: t.sources, destination: t.destination ?? { kind: "pc" as const, path: "" } };
  const device = devices.find((d) => d.id === deviceIdOf(ends));
  const targetDrive = allDevices.find((d) => isDrive(d.kind) && d.storageRoots[0] && t.destination?.path.toLowerCase().startsWith(d.storageRoots[0].path.toLowerCase()));
  const toPc = isToPc(t.destination);
  const betweenDrives = !fromDevice && toPc;
  const deviceName = (betweenDrives ? targetDrive : device)?.displayName ?? (betweenDrives ? "the drive" : "the device");
  const place = placeWords(ends, deviceName);
  const drive = toPc ? /^[a-z]:/i.exec(t.destination?.path ?? "")?.[0].toUpperCase() : undefined;
  const moving = t.options.mode === "move";
  const [showTaken, setShowTaken] = useState(false);
  const asking = !!t.plan?.destinationExists && !t.options.policy;
  const blocked = !t.plan
    ? t.sources.length === 0
      ? "Choose what to copy."
      : !t.destination
        ? "Choose where it goes."
        : t.planning
          ? "Checking…"
          : null
    : t.plan.shortfallBytes > 0
      ? !t.choice?.count
        ? "Tick what to copy."
        : t.choice.fits
          ? null
          : "Untick until it fits."
      : t.plan.tooLargeFiles.length > 0 && !t.options.skipTooLarge
        ? "Skip the files over 4 GB, or choose another target."
        : asking
          ? "Choose what to do with what is there."
          : null;
  const nothing = t.plan?.totalFiles === 0 && t.plan.shortfallBytes === 0;

  const addFolders = async () => {
    const picked = await open({ directory: true, multiple: true, title: "Choose folders to copy" });
    const paths = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
    if (paths.length) t.setSources([...t.sources, ...paths.map((path): LocationDto => ({ kind: "pc", path }))]);
  };

  const choosePolicy = async (policy: NonNullable<typeof t.options.policy>) => {
    if (policy === "replace") {
      const folder = baseName(t.sources[0]?.path ?? "");
      const ok = await confirm({
        title: `Replace ${folder} ${place}?`,
        message: t.plan?.replaceRemoves === false
          ? "Every file is copied again over the old one, which is gone for good. Files with other names stay."
          : toPc
          ? `What is there now under the same names goes to the Recycle Bin first, then ${folder} is copied again.`
          : `The folder ${folder} on ${deviceName} is deleted for good first, then copied again.`,
        confirmLabel: "Replace",
        danger: true,
      });
      if (!ok) return;
    }
    t.update({ policy });
  };

  return (
    <div className="fixed inset-0 z-40 flex justify-end" onKeyDown={(e) => e.key === "Escape" && !asking && close()}>
      <motion.button
        type="button"
        aria-label="Close"
        tabIndex={-1}
        className="absolute inset-0 bg-black/40 backdrop-blur-[2px]"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        onClick={close}
      />
      <motion.div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-label="New transfer"
        tabIndex={-1}
        initial={reduced ? { opacity: 0 } : { x: 480 }}
        animate={reduced ? { opacity: 1 } : { x: 0 }}
        transition={MOTION.spring.gentle}
        className="sheet relative flex h-full w-[min(480px,100vw)] flex-col gap-5 overflow-y-auto rounded-none p-6 outline-none"
      >
        <header className="flex items-center justify-between">
          <h2 className="font-display text-[28px] font-bold">{moving ? "Move" : "New transfer"}</h2>
          <Button variant="ghost" label="Close" onClick={close}>
            <AppIcon name="close" />
          </Button>
        </header>

        <section aria-label="What" className="flex flex-col gap-2">
          <h3 className="eyebrow">What</h3>
          {t.sources.length > 0 && (
            <ul className="flex flex-col gap-1">
              {t.sources.map((source) => (
                <li key={source.path} className="flex items-center gap-2 text-[14px]">
                  <AppIcon name="folder" size={16} />
                  <span className="flex min-w-0 flex-1 flex-col" title={source.path}>
                    <span className="truncate font-semibold">{baseName(source.path)}</span>
                    <span className="truncate text-[12px] text-muted">{source.path}</span>
                  </span>
                  <Button variant="ghost" label={`Remove ${baseName(source.path)}`} onClick={() => t.setSources(t.sources.filter((s) => s !== source))}>
                    <AppIcon name="close" size={14} />
                  </Button>
                </li>
              ))}
            </ul>
          )}
          {fromDevice ? (
            <p className="text-[13px] text-muted">From {deviceName}. To add more, select them together in Browse.</p>
          ) : (
            <div className="flex flex-wrap gap-2">
              <Button onClick={() => void addFolders()}>
                <AppIcon name="plus" size={16} /> Add folders
              </Button>
              {t.sources.length === 0 && (
                <Button variant="ghost" onClick={() => (close(), void navigate("/browse"))}>
                  Pick files in Browse
                </Button>
              )}
            </div>
          )}
        </section>

        <section aria-label="Where" className="flex flex-col gap-2">
          <h3 className="eyebrow">Where</h3>
          {fromDevice ? (
            <PcDestination destination={t.destination} onChange={t.setDestination} />
          ) : (
            <AnyDestination devices={devices} destination={t.destination} onChange={t.setDestination} onLeave={close} />
          )}
          {t.destination?.kind === "device" && (
            <PresetChips
              presets={t.presets}
              selectedId={t.options.presetId}
              onPick={t.applyPreset}
              onSave={(label) => void t.savePreset(label)}
              onRename={(preset, label) => void t.renamePreset(preset, label)}
              onDelete={(preset) => void t.deletePreset(preset)}
              canSave={!!t.destination.path}
            />
          )}
        </section>

        <section aria-label="Copy or move" className="flex flex-col gap-2">
          <div role="radiogroup" aria-label="Copy or move" className="inline-flex w-fit rounded-full border border-line p-1">
            {(["copy", "move"] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                role="radio"
                aria-checked={t.options.mode === mode}
                onClick={() => t.update({ mode })}
                className={`rounded-full px-4 py-1 text-[13px] ${t.options.mode === mode ? "brand-bg" : "text-muted"}`}
              >
                {mode === "copy" ? "Copy" : "Move"}
              </button>
            ))}
          </div>
          {moving && (
            <p className="text-[13px] text-muted">The originals on {fromDevice ? deviceName : "this PC"} are removed one by one, each after its copy is checked.</p>
          )}
        </section>

        {t.plan?.whatFits && !showTaken && (
          <WhatFits plan={t.plan} fit={t.plan.whatFits} place={place} chosen={t.chosen} onChoose={t.choose} onShowTaken={() => setShowTaken(true)} />
        )}
        {showTaken && t.destination && (
          <SpaceTaken root={storageRootOf(t.destination)} deviceName={toPc ? undefined : deviceName} onBack={() => setShowTaken(false)} onDeleted={t.planAgain} />
        )}
        {!t.plan?.whatFits && !showTaken && <PlanSummary
          plan={t.plan}
          planning={t.planning}
          place={place}
          showLanes={!betweenDrives}
          freeLabel={drive ? `free on ${drive}` : "free on the destination"}
          skipTooLarge={t.options.skipTooLarge}
          onSkipTooLarge={(skipTooLarge) => t.update({ skipTooLarge })}
        />}

        <details className="text-[13px]">
          <summary className="cursor-pointer text-muted">Options</summary>
          <div className="mt-3 grid grid-cols-2 gap-3">
            <label className="flex flex-col gap-1">
              Check copies by
              <select
                value={t.options.verifyMode ?? settings?.verifyMode ?? "size"}
                onChange={(e) => t.update({ verifyMode: e.target.value as "size" | "hash" })}
                className="sheet rounded-md px-2 py-1"
              >
                <option value="size">Size (fast)</option>
                <option value="hash">Content (SHA-256)</option>
              </select>
            </label>
            {!betweenDrives && <label className="flex flex-col gap-1">
              Lanes
              <select value={t.options.lanes ?? settings?.lanes ?? 3} onChange={(e) => t.update({ lanes: Number(e.target.value) })} className="sheet rounded-md px-2 py-1">
                {[1, 2, 3, 4, 5, 6, 7, 8].map((n) => (
                  <option key={n} value={n}>
                    {n}
                  </option>
                ))}
              </select>
            </label>}
          </div>
        </details>

        {t.error && (
          <p role="alert" className="flex items-start gap-2 text-[13px] text-error">
            <AppIcon name="error" size={16} /> {messageFor(t.error)}
          </p>
        )}

        <footer className="sticky -bottom-6 -mx-6 -mb-6 mt-auto flex items-center justify-between gap-3 border-t border-line bg-surface px-6 py-4">
          <span className="text-[13px] text-muted" aria-live="polite">
            {blocked}
          </span>
          <Button variant="solid" disabled={!!blocked || t.starting} working={t.starting} onClick={() => (nothing ? close() : void t.start())}>
            {nothing ? "Done" : t.plan?.whatFits ? `${moving ? "Move" : "Copy"} what fits` : moving ? "Move" : "Start"}
          </Button>
        </footer>
      </motion.div>
      <ConflictDialog
        open={asking}
        folder={baseName(t.sources[0]?.path ?? "")}
        place={place}
        toPc={toPc}
        mode={t.options.mode}
        plan={t.plan ?? undefined}
        onChoose={(policy) => void choosePolicy(policy)}
        onCancel={close}
      />
    </div>
  );
}
