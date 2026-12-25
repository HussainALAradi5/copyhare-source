import { motion, useReducedMotion } from "motion/react";
import { useNavigate } from "react-router";
import emblem from "../../assets/emblem.svg";
import { Button } from "../../components/common/button/button";
import { EmptyState } from "../../components/common/feedback/empty-state";
import { Skeleton } from "../../components/common/feedback/skeleton";
import { Slide } from "../../components/common/motion/slide";
import { AdbStatusBanner } from "../../components/devices/adb-status-banner";
import { ReplaceCopyQuestion } from "../../components/shell/replace-copy-question";
import { DeviceList } from "../../components/devices/device-list";
import { isAndroid } from "../../interfaces/enums/devices/device-kind";
import { useDevicesStore } from "../../stores/devices/devices-store";

function greeting(hour: number): string {
  if (hour < 5) return "Good night";
  if (hour < 12) return "Good morning";
  if (hour < 18) return "Good afternoon";
  return "Good evening";
}

/** The first screen: every device at a glance. Quick actions, transfers, and the drop zone come with phases 04 and 05. */
export function HomePage() {
  const reduce = useReducedMotion();
  const navigate = useNavigate();
  const { devices, adb, loaded, installAdb, chooseAdb, restartAdb } = useDevicesStore();
  const hasAndroid = devices.some((d) => isAndroid(d.kind));
  const open = (id: string) => void navigate(`/devices/${id}`);

  return (
    <div className="flex flex-col gap-6">
      <Slide>
        <p className="eyebrow">{greeting(new Date().getHours())}</p>
        <h1 className="mt-1 font-display text-[34px] font-bold leading-tight">What shall we move today?</h1>
      </Slide>
      <ReplaceCopyQuestion />
      <AdbStatusBanner status={adb} onInstall={() => void installAdb()} onChoosePath={() => void chooseAdb()} onRestart={() => void restartAdb()} />
      {loaded && !hasAndroid && (
        <Slide delay={0.03}>
          <section aria-label="Devices" className="sheet relative grid min-h-[260px] place-items-center overflow-hidden rounded-[22px] border-dashed border-brand/35">
            <EmptyState
              art={
                <motion.img
                  src={emblem}
                  alt=""
                  className="mb-2 size-24"
                  animate={reduce ? undefined : { y: [0, -8, 0] }}
                  transition={{ duration: 6, ease: "easeInOut", repeat: Infinity }}
                />
              }
              title="No devices yet"
              text="Plug in your Android device with a USB cable. CopyHare will find it here, ready to copy."
              action={<Button onClick={() => void navigate("/setup")}>How to set up a device</Button>}
            />
          </section>
        </Slide>
      )}
      {!loaded ? (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-3" aria-hidden>
          {[0, 1, 2].map((i) => (
            <Skeleton key={i} className="h-[150px] rounded-[18px]" />
          ))}
        </div>
      ) : (
        <DeviceList devices={devices} onOpen={(d) => open(d.id)} />
      )}
    </div>
  );
}
