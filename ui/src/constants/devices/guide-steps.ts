import type { IconName } from "../ui/icons";

export interface GuideStep {
  title: string;
  text: string;
  icon: IconName;
}

/** Steps 0 to 6; the driver step is shown instead when Windows has no ADB driver. */
export const GUIDE_STEPS: GuideStep[] = [
  { title: "Plug in your device", text: "Connect it to this PC with a USB data cable. A charge-only cable is not enough.", icon: "plug" },
  { title: "Open About phone", text: "On the device, open Settings, then About phone (on some devices: About device, or System, then About).", icon: "phone" },
  { title: "Tap Build number 7 times", text: "Tap Build number seven times until it says you are now a developer. Enter your PIN if asked.", icon: "phone" },
  { title: "Open Developer options", text: "Go back to Settings and open System, then Developer options (on some devices it is in Settings itself).", icon: "settings" },
  { title: "Turn on USB debugging", text: "Turn on USB debugging and confirm. Keep the cable plugged in.", icon: "usb" },
  { title: "Tap Allow on the device", text: "Unlock the device and tap Allow. Tick “Always allow from this computer” so it is not asked again.", icon: "check" },
];

export const DRIVER_STEP: GuideStep = {
  title: "Install the USB driver",
  text: "Windows sees the device but has no ADB driver for it. Download Google's USB driver, then in Device Manager right-click the device, choose Update driver, and point it at the downloaded folder.",
  icon: "drive",
};
