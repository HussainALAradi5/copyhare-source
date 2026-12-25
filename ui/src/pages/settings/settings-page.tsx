import { useEffect, useState } from "react";
import { Button } from "../../components/common/button/button";
import { ErrorState } from "../../components/common/feedback/error-state";
import { Skeleton } from "../../components/common/feedback/skeleton";
import { Choices } from "../../components/common/form/choices";
import { Switch } from "../../components/common/form/switch";
import { Slide } from "../../components/common/motion/slide";
import { CopyBar } from "../../components/copy-window/copy-bar";
import { LicensesDialog } from "../../components/settings/licenses-dialog";
import { SettingCard } from "../../components/settings/setting-card";
import { SettingRow } from "../../components/settings/setting-row";
import { UpdateActions } from "../../components/updates/update-actions";
import { ReplaceCopySwitch } from "../../components/shell/replace-copy-switch";
import { SPEED_LIMITS } from "../../constants/transfers/speed-limits";
import { useMedia } from "../../hooks/common/use-media";
import type { AppFolder } from "../../interfaces/dtos/settings/settings-dto";
import type { AppDocument } from "../../interfaces/dtos/updates/update-dtos";
import { appService } from "../../services/common/app-service";
import { toAppError } from "../../services/common/app-error";
import { messageFor, notify } from "../../services/feedback";
import { barStyleChoice, copyViewChoice, textSizeChoice, useIsStandardDisplay } from "../../services/settings/display-settings";
import { settingsService } from "../../services/settings/settings-service";
import { setBackgroundMotion, useBackgroundMotion } from "../../services/theme/background-service";
import { setTheme, useTheme } from "../../services/theme/theme-service";
import { useAppStore } from "../../stores/common/app-store";
import { useHelpStore } from "../../stores/common/help-store";
import { useDevicesStore } from "../../stores/devices/devices-store";
import { useUpdatesStore } from "../../stores/updates/updates-store";
import { useSettingsStore } from "../../stores/settings/settings-store";
import { historyWords, isStandard } from "../../utilities/settings/settings-words";
import { lookedWords } from "../../utilities/settings/update-words";
import { limitWords } from "../../utilities/transfers/speed-words";
import "../../styles/copy-window.css";

const HISTORY_DAYS = [0, 365, 90, 30];

const openFolder = (folder: AppFolder) => void settingsService.openFolder(folder).catch((reason: unknown) => notify("error", messageFor(toAppError(reason))));

const openDocument = (document: AppDocument) => void appService.openDocument(document).catch((reason: unknown) => notify("error", messageFor(toAppError(reason))));

function BarExample({ classic }: { classic: boolean }) {
  return (
    <span aria-hidden className="block w-36 pt-3">
      <CopyBar done={0.6} phase="running" look={classic ? "classic" : "plane"} label="" valueText="" example />
    </span>
  );
}

/** Every choice, one page (copyhare-docs: ui/pages/settings/settings.md). */
export function SettingsPage() {
  const { settings, error, load, change, keepHistory, reset } = useSettingsStore();
  useEffect(() => void load(), [load]);
  const info = useAppStore((s) => s.info);
  const adb = useDevicesStore((s) => s.adb);
  const chooseAdb = useDevicesStore((s) => s.chooseAdb);
  const showShortcuts = useHelpStore((s) => s.show);
  const updates = useUpdatesStore();
  const [licenses, setLicenses] = useState(false);

  const theme = useTheme();
  const background = useBackgroundMotion();
  const textSize = textSizeChoice.use();
  const copyView = copyViewChoice.use();
  const barStyle = barStyleChoice.use();
  const standardDisplay = useIsStandardDisplay();
  const contrast = useMedia("(forced-colors: active)");
  const noMotion = useMedia("(prefers-reduced-motion: reduce)");
  const untouched = standardDisplay && settings !== null && isStandard(settings);

  return (
    <div className="mx-auto flex max-w-3xl flex-col gap-4">
      <Slide>
        <h1 className="font-display text-[34px] font-bold leading-tight">Settings</h1>
        <p className="mt-1 text-muted">Every change applies at once.</p>
      </Slide>

      {error && !settings && <ErrorState message={messageFor(error)} onRetry={() => void load()} />}
      {!error && !settings && <div role="status" aria-label="Loading settings"><Skeleton className="h-40 rounded-lg" /></div>}

      <SettingCard title="Look">
        <SettingRow label="Colours" help={contrast ? "A Windows contrast theme is on, so Windows' colours are used." : undefined}>
          {(help) => <Choices label="Colours" describedBy={help} value={theme} onChange={setTheme} choices={[{ value: "light", label: "Light" }, { value: "dark", label: "Dark" }]} />}
        </SettingRow>
        <SettingRow label="Background" help={noMotion ? "Windows has animations switched off, so the background stays still." : "The sheets of paper behind the pages."}>
          {(help) => <Choices label="Background" describedBy={help} value={background} onChange={setBackgroundMotion} choices={[{ value: "moving", label: "Moving" }, { value: "still", label: "Still" }]} />}
        </SettingRow>
        <SettingRow label="Text size" help="Makes everything larger, in the copy window too.">
          {(help) => <Choices label="Text size" describedBy={help} value={textSize} onChange={textSizeChoice.set} choices={(["100", "112", "125", "150"] as const).map((value) => ({ value, label: `${value}%` }))} />}
        </SettingRow>
      </SettingCard>

      {settings && (
        <SettingCard title="Copying">
          <SettingRow label="Replace Windows copy" help="CopyHare does every copy and paste it can in Explorer. Windows keeps moves inside one drive, which take no time, and folders that need administrator rights.">
            {() => <ReplaceCopySwitch bare />}
          </SettingRow>
          <SettingRow label="When a device comes back" help="After the cable was pulled out during a copy.">
            {(help) => (
              <Choices
                label="When a device comes back"
                describedBy={help}
                value={settings.whenDeviceReturns}
                onChange={(value) => void change("whenDeviceReturns", value)}
                choices={[{ value: "resume", label: "Resume by itself" }, { value: "ask", label: "Ask me" }]}
              />
            )}
          </SettingRow>
          <SettingRow label="Keep the PC awake while copying" help="The screen may still turn off.">
            {(help) => <Switch label="Keep the PC awake while copying" describedBy={help} checked={settings.keepAwake} onChange={(on) => void change("keepAwake", on)} />}
          </SettingRow>
          <SettingRow label="Speed limit for new copies" help="You can change it for each copy while it runs.">
            {(help) => (
              <Choices
                label="Speed limit for new copies"
                describedBy={help}
                value={settings.speedLimit}
                onChange={(value) => void change("speedLimit", value)}
                choices={SPEED_LIMITS.map((value) => ({ value, label: limitWords(value) }))}
              />
            )}
          </SettingRow>
        </SettingCard>
      )}

      <SettingCard title="Copy window">
        {settings && (
          <SettingRow label="Copies you start here show in" help="Pastes in Explorer always open the small window. The page Transfers lists every copy.">
            {(help) => (
              <Choices
                label="Copies you start here show in"
                describedBy={help}
                value={settings.showCopiesIn}
                onChange={(value) => void change("showCopiesIn", value)}
                choices={[{ value: "smallWindow", label: "Small window" }, { value: "both", label: "Both" }, { value: "mainWindow", label: "This window" }]}
              />
            )}
          </SettingRow>
        )}
        <SettingRow label="Opens as" help="The button at its top switches while it is open.">
          {(help) => <Choices label="Opens as" describedBy={help} value={copyView} onChange={copyViewChoice.set} choices={[{ value: "small", label: "Small" }, { value: "large", label: "Large" }]} />}
        </SettingRow>
        <SettingRow label="Bar">
          {() => (
            <Choices
              label="Bar"
              value={barStyle}
              onChange={barStyleChoice.set}
              choices={[
                { value: "plane", label: "Plane", picture: <BarExample classic={false} /> },
                { value: "classic", label: "Classic stripes", picture: <BarExample classic /> },
              ]}
            />
          )}
        </SettingRow>
      </SettingCard>

      {settings && (
        <>
          <SettingCard title="History">
            <SettingRow label="Keep copies" help="Older ones leave the list by themselves. Copied files are never touched.">
              {(help) => (
                <Choices label="Keep copies" describedBy={help} value={settings.historyDays} onChange={(days) => void keepHistory(days)} choices={HISTORY_DAYS.map((value) => ({ value, label: historyWords(value) }))} />
              )}
            </SettingRow>
          </SettingCard>

          <SettingCard title="Devices">
            <SettingRow label="Show emulators" help="Android emulators that run on this PC.">
              {(help) => <Switch label="Show emulators" describedBy={help} checked={settings.showEmulators} onChange={(on) => void change("showEmulators", on)} />}
            </SettingRow>
            <SettingRow label="Photo mode for big copies" help="Faster and steadier for many small files. The device is not shown in Explorer until the copy ends.">
              {(help) => <Switch label="Photo mode for big copies" describedBy={help} checked={settings.photoMode} onChange={(on) => void change("photoMode", on)} />}
            </SettingRow>
            <SettingRow label="Android connection (adb.exe)" help={adb?.path ?? "Not found yet. Install it on the Devices page, or choose one."}>
              {() => <Button onClick={() => void chooseAdb()}>Choose another</Button>}
            </SettingRow>
          </SettingCard>

          <SettingCard title="Advanced" closed>
            <SettingRow label="Check files after copying" help="The whole content reads every file twice, so a copy takes clearly longer.">
              {(help) => (
                <Choices
                  label="Check files after copying"
                  describedBy={help}
                  value={settings.verifyMode}
                  onChange={(value) => void change("verifyMode", value)}
                  choices={[{ value: "size", label: "Size" }, { value: "hash", label: "Whole content" }]}
                />
              )}
            </SettingRow>
            <SettingRow label="Copies at once for one device" help="The others wait their turn. Copies that run already go on.">
              {(help) => (
                <Choices label="Copies at once for one device" describedBy={help} value={settings.copiesAtOnce} onChange={(value) => void change("copiesAtOnce", value)} choices={[1, 2, 3].map((value) => ({ value, label: String(value) }))} />
              )}
            </SettingRow>
            <SettingRow label="Lanes for one copy" help="How many files travel side by side. More is not always faster.">
              {(help) => (
                <Choices label="Lanes for one copy" describedBy={help} value={settings.lanes} onChange={(value) => void change("lanes", value)} choices={[1, 2, 3, 4, 5, 6, 7, 8].map((value) => ({ value, label: String(value) }))} />
              )}
            </SettingRow>
          </SettingCard>
        </>
      )}

      <SettingCard title="About">
        <SettingRow label={info ? `CopyHare ${info.version}` : "CopyHare"} help={updates.ready ? `CopyHare ${updates.ready.version} is ready` : lookedWords(updates.lastLookAt)}>
          {() => updates.ready ? <UpdateActions update={updates.ready} /> : <Button disabled={updates.looking} onClick={() => void updates.look()}>{updates.looking ? "Checking…" : "Check for updates"}</Button>}
        </SettingRow>
        {settings && (
          <SettingRow label="Look for updates by itself" help={settings.installUpdates ? "Once a day." : "Once a day. Nothing is installed without you."}>
            {(help) => <Switch label="Look for updates by itself" describedBy={help} checked={settings.lookForUpdates} onChange={(on) => void change("lookForUpdates", on)} />}
          </SettingRow>
        )}
        {settings && (
          <SettingRow label="Install updates by itself" help="While CopyHare waits in the tray and no copy is running or paused.">
            {(help) => <Switch label="Install updates by itself" describedBy={help} checked={settings.lookForUpdates && settings.installUpdates} disabled={!settings.lookForUpdates} onChange={(on) => void change("installUpdates", on)} />}
          </SettingRow>
        )}
        <SettingRow label="Help and terms">
          {() => (
            <div className="flex flex-wrap gap-2">
              <Button onClick={showShortcuts}>Keyboard shortcuts</Button>
              <Button onClick={() => openDocument("terms")}>Terms</Button>
              <Button onClick={() => setLicenses(true)}>Licenses</Button>
            </div>
          )}
        </SettingRow>
        <SettingRow label="Files of CopyHare" help={info?.dataDir}>
          {() => (
            <div className="flex flex-wrap gap-2">
              <Button onClick={() => openFolder("data")}>Open data folder</Button>
              <Button onClick={() => openFolder("logs")}>Open log folder</Button>
            </div>
          )}
        </SettingRow>
      </SettingCard>

      <div className="flex flex-wrap items-center gap-4 pb-2">
        <Button disabled={settings === null || untouched} onClick={() => void reset()}>Return everything to default</Button>
        {untouched && <p className="text-[13px] text-muted">Everything is at its default.</p>}
      </div>
      <LicensesDialog open={licenses} onClose={() => setLicenses(false)} onReadAll={() => openDocument("notices")} />
    </div>
  );
}
