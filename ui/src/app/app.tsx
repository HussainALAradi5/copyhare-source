import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { Route, Routes, useNavigate } from "react-router";
import { EVENTS } from "../config/events";
import { AppShell } from "../components/common/layout/app-shell";
import { ShortcutsDialog } from "../components/common/help/shortcuts-dialog";
import { useAppShortcuts } from "../hooks/common/use-app-shortcuts";
import { useDebugErrorShortcut } from "../hooks/common/use-debug-error-shortcut";
import { BrowserPage } from "../pages/browse/browser-page";
import { DeviceDetailPage } from "../pages/devices/device-detail-page";
import { DevicesPage } from "../pages/devices/devices-page";
import { UsbDebuggingGuidePage } from "../pages/devices/usb-debugging-guide-page";
import { HistoryPage } from "../pages/history/history-page";
import { HomePage } from "../pages/home/home-page";
import { SettingsPage } from "../pages/settings/settings-page";
import { QueuePage } from "../pages/transfers/queue-page";
import { TransferDetailPage } from "../pages/transfers/transfer-detail-page";
import { UpdateLine } from "../components/updates/update-line";
import { useUpdatesStore } from "../stores/updates/updates-store";
import { DropOverlay } from "../components/shell/drop-overlay";
import { useOpenRequests } from "../hooks/shell/use-open-requests";
import { NewTransferSheet } from "../components/transfers/new-transfer-sheet";
import { useTransfersStore } from "../stores/transfers/transfers-store";
import { useSettingsStore } from "../stores/settings/settings-store";
import { useShellStore } from "../stores/shell/shell-store";
import { useAppStore } from "../stores/common/app-store";
import { useDevicesStore } from "../stores/devices/devices-store";
import { NAV_ITEMS } from "./navigation";

export function App() {
  const { info, health, loading, refresh } = useAppStore();
  const adb = useDevicesStore((s) => s.adb);
  const startDevices = useDevicesStore((s) => s.start);
  useEffect(() => {
    void refresh();
  }, [refresh]);
  useEffect(() => startDevices(), [startDevices]);
  const startTransfers = useTransfersStore((s) => s.start);
  const sheet = useTransfersStore((s) => s.sheet);
  useEffect(() => startTransfers(), [startTransfers]);
  const startShell = useShellStore((s) => s.start);
  useEffect(() => startShell(), [startShell]);
  const startUpdates = useUpdatesStore((s) => s.start);
  useEffect(() => startUpdates(), [startUpdates]);
  // "Open in CopyHare" from a copy window.
  const navigate = useNavigate();
  useEffect(() => {
    const stop = listen<string>(EVENTS.shell.openTransfer, ({ payload }) => void navigate(`/transfers/${payload}`));
    return () => void stop.then((fn) => fn());
  }, [navigate]);
  const loadSettings = useSettingsStore((s) => s.load);
  useEffect(() => void loadSettings(), [loadSettings]);
  useOpenRequests();
  useAppShortcuts();
  useDebugErrorShortcut();

  return (
    <AppShell nav={NAV_ITEMS} status={{ health, adb, version: info?.version, loading }} notice={<UpdateLine />}>
      <Routes>
        <Route path="/" element={<HomePage />} />
        <Route path="/devices" element={<DevicesPage />} />
        <Route path="/devices/:deviceId" element={<DeviceDetailPage />} />
        <Route path="/devices/:deviceId/setup" element={<UsbDebuggingGuidePage />} />
        <Route path="/setup" element={<UsbDebuggingGuidePage />} />
        <Route path="/browse" element={<BrowserPage />} />
        <Route path="/transfers" element={<QueuePage />} />
        <Route path="/transfers/:id" element={<TransferDetailPage />} />
        <Route path="/history" element={<HistoryPage />} />
        <Route path="/history/:id" element={<TransferDetailPage />} />
        <Route path="/settings" element={<SettingsPage />} />
      </Routes>
      {sheet && <NewTransferSheet sources={sheet.sources} destination={sheet.destination} mode={sheet.mode} />}
      <DropOverlay />
      <ShortcutsDialog />
    </AppShell>
  );
}
