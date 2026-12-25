import { openUrl } from "@tauri-apps/plugin-opener";
import { motion, useReducedMotion } from "motion/react";
import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router";
import { Button } from "../../components/common/button/button";
import { AppIcon } from "../../components/common/icon/app-icon";
import { UsbDebuggingGuideSteps } from "../../components/devices/usb-debugging-guide-steps";
import { GUIDE_STEPS } from "../../constants/devices/guide-steps";
import { stepFor } from "../../utilities/devices/guide-step";
import { isAndroid } from "../../interfaces/enums/devices/device-kind";
import { isReady } from "../../interfaces/enums/devices/device-state";
import { announce } from "../../stores/common/announcer-store";
import { useDevicesStore } from "../../stores/devices/devices-store";

const GOOGLE_USB_DRIVER_URL = "https://developer.android.com/studio/run/win-usb";
const LAST = GUIDE_STEPS.length - 1;

/** Turn on USB debugging and allow the PC; finishes by itself when the device becomes ready. */
export function UsbDebuggingGuidePage() {
  const { deviceId } = useParams();
  const navigate = useNavigate();
  const reduce = useReducedMotion();
  const reload = useDevicesStore((s) => s.reload);
  const device = useDevicesStore((s) =>
    deviceId
      ? s.devices.find((d) => d.id === deviceId)
      : (s.devices.find((d) => isAndroid(d.kind) && d.kind !== "emulator" && !isReady(d.state)) ??
        s.devices.find((d) => d.kind === "androidDevice")),
  );
  const wanted = stepFor(device);
  const [step, setStep] = useState(wanted ?? 0);
  const [lastWanted, setLastWanted] = useState(wanted);
  // Jump ahead (or back to "plug in") when the device's state changes; the user may still move by hand.
  if (wanted !== lastWanted) {
    setLastWanted(wanted);
    if (wanted !== null) setStep(wanted);
  }
  const done = wanted === null;

  useEffect(() => {
    if (done && device) announce(`${device.displayName} is connected`);
  }, [done, device]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") void navigate(-1);
      if (event.key === "ArrowRight") setStep((s) => Math.min(LAST, s + 1));
      if (event.key === "ArrowLeft") setStep((s) => Math.max(0, s - 1));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate]);

  return (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-6">
      <div className="flex items-center justify-between">
        <h1 className="font-display text-[34px] font-bold leading-tight">Set up {device?.displayName ?? "your device"}</h1>
        <Button variant="ghost" label="Close (Escape)" onClick={() => void navigate(-1)}>
          <AppIcon name="close" size={18} />
        </Button>
      </div>
      <section className="sheet flex flex-col gap-6 rounded-[22px] p-6">
        {done ? (
          <div className="flex flex-col items-center gap-4 py-6 text-center">
            <motion.span
              className="grid size-16 place-items-center rounded-full bg-success/15 text-success"
              initial={{ scale: reduce ? 1 : 0.6, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              transition={{ type: "spring", stiffness: 260, damping: 18 }}
            >
              <AppIcon name="check" size={32} />
            </motion.span>
            <h2 className="font-display text-[28px] font-bold">Connected</h2>
            <p className="text-muted">{device?.displayName} is ready to copy.</p>
            <div className="flex gap-2">
              <Button onClick={() => void navigate("/")}>Back to home</Button>
              {device && (
                <Button variant="primary" onClick={() => void navigate(`/devices/${device.id}`)}>
                  Open device
                </Button>
              )}
            </div>
          </div>
        ) : (
          <>
            <UsbDebuggingGuideSteps currentStep={step} problem={device?.problem} />
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="ghost" disabled={step === 0} onClick={() => setStep((s) => Math.max(0, s - 1))}>
                <AppIcon name="back" size={16} />
                Back
              </Button>
              <span className="flex-1" />
              {device?.problem === "DEVICE_DRIVER_MISSING" && (
                <Button onClick={() => void openUrl(GOOGLE_USB_DRIVER_URL)}>
                  Open Google's USB driver page
                  <AppIcon name="external" size={14} />
                </Button>
              )}
              <Button onClick={() => void reload()}>I did this</Button>
              {step < LAST && (
                <Button variant="primary" onClick={() => setStep((s) => Math.min(LAST, s + 1))}>
                  Next
                  <AppIcon name="next" size={16} />
                </Button>
              )}
            </div>
          </>
        )}
      </section>
    </div>
  );
}
