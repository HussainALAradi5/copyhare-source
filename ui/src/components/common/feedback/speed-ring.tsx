import { useEffect, useId, useRef } from "react";
import { announce } from "../../../stores/common/announcer-store";

export interface SpeedRingProps {
  /** 0 to 1. */
  value: number;
  /** What is in progress, for screen readers: "Sending to AYN Thor". */
  label: string;
  /** The large figure under the ring: "31.4 MB/s". */
  speed?: string;
  /** The line under the speed: "117,201 of 183,018 files · 9 min left". */
  detail?: string;
  size?: number;
}

/** The carbon stripe, around the ring: the copy colours in order. */
const STRIPE = ["--hd-copy-red", "--hd-copy-yellow", "--hd-copy-teal", "--hd-copy-blue", "--hd-copy-purple"];

/**
 * The live copy's progress (design/motion.md): a ring in the carbon stripe with the percent inside, a large
 * speed under it, then files and time left. Announces every 10 % so screen reader users hear it move.
 */
export function SpeedRing({ value, label, speed, detail, size = 132 }: SpeedRingProps) {
  const percent = Math.round(Math.min(1, Math.max(0, value)) * 100);
  const gradient = useId();
  const lastStep = useRef(Math.floor(percent / 10));
  useEffect(() => {
    const step = Math.floor(percent / 10);
    if (step !== lastStep.current) {
      lastStep.current = step;
      announce(`${label}: ${percent} percent`);
    }
  }, [percent, label]);

  const stroke = 11;
  const radius = (size - stroke) / 2;
  const circumference = 2 * Math.PI * radius;
  const spoken = [`${percent} percent`, speed, detail].filter(Boolean).join(", ");
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent}
      aria-valuetext={spoken}
      className="inline-flex flex-col items-center text-center"
    >
      <div className="relative grid place-items-center" style={{ width: size, height: size }}>
        <svg width={size} height={size} className="-rotate-90" aria-hidden>
          <defs>
            <linearGradient id={gradient} x1="0" y1="0" x2="1" y2="1">
              {STRIPE.map((name, index) => (
                <stop key={name} offset={index / (STRIPE.length - 1)} style={{ stopColor: `var(${name})` }} />
              ))}
            </linearGradient>
          </defs>
          <circle cx={size / 2} cy={size / 2} r={radius} fill="none" stroke="var(--hd-line)" strokeWidth={stroke} />
          <circle
            cx={size / 2}
            cy={size / 2}
            r={radius}
            fill="none"
            stroke={`url(#${gradient})`}
            strokeWidth={stroke}
            strokeLinecap="round"
            strokeDasharray={circumference}
            strokeDashoffset={circumference * (1 - percent / 100)}
            style={{ transition: "stroke-dashoffset var(--hd-duration-slow) var(--hd-ease-standard)" }}
          />
        </svg>
        <span className="absolute font-display text-[28px] font-bold">{percent}%</span>
      </div>
      {speed && <span className="mt-3 font-display text-[26px] font-bold leading-none">{speed}</span>}
      {detail && <span className="mt-1.5 text-[13px] text-muted">{detail}</span>}
    </div>
  );
}
