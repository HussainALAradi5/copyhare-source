import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { MOTION } from "../../constants/ui/motion";
import { AppIcon } from "../common/icon/app-icon";
import { DRIVER_STEP, GUIDE_STEPS } from "../../constants/devices/guide-steps";

export interface UsbDebuggingGuideStepsProps {
  currentStep: number;
  problem?: string;
}

/** One step at a time, each a heading, with "Step 3 of 6" for screen readers. */
export function UsbDebuggingGuideSteps({ currentStep, problem }: UsbDebuggingGuideStepsProps) {
  const reduce = useReducedMotion();
  const driver = problem === "DEVICE_DRIVER_MISSING";
  const step = driver ? DRIVER_STEP : (GUIDE_STEPS[currentStep] ?? GUIDE_STEPS[0]!);
  return (
    <div className="flex flex-col gap-5">
      {!driver && (
        <ol className="flex gap-1.5" aria-label="Progress">
          {GUIDE_STEPS.map((s, index) => (
            <li key={s.title} className={`h-1 flex-1 rounded-full ${index <= currentStep ? "brand-bg" : "bg-line"}`}>
              <span className="sr-only">
                {s.title}
                {index < currentStep ? ", done" : index === currentStep ? ", current" : ""}
              </span>
            </li>
          ))}
        </ol>
      )}
      <AnimatePresence mode="wait" initial={false}>
        <motion.div
          key={step.title}
          initial={{ opacity: 0, x: reduce ? 0 : 16 }}
          animate={{ opacity: 1, x: 0 }}
          exit={{ opacity: 0, x: reduce ? 0 : -16 }}
          transition={{ duration: MOTION.duration.base, ease: MOTION.ease.standard }}
          className="flex items-start gap-4"
        >
          <span className="grid size-14 shrink-0 place-items-center rounded-2xl bg-brand-fill/12 text-brand">
            <AppIcon name={step.icon} size={28} />
          </span>
          <div className="flex flex-col gap-2" aria-live="polite">
            <p className="eyebrow">{driver ? "Driver" : `Step ${currentStep + 1} of ${GUIDE_STEPS.length}`}</p>
            <h2 className="font-display text-[26px] font-bold leading-tight">{step.title}</h2>
            <p className="max-w-xl text-muted">{step.text}</p>
          </div>
        </motion.div>
      </AnimatePresence>
    </div>
  );
}
