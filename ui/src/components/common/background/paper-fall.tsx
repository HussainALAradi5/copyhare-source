import { useEffect, useRef } from "react";
import { useReducedMotion } from "motion/react";
import { MOTION } from "../../../constants/ui/motion";
import { useTheme } from "../../../services/theme/theme-service";
import { useBackgroundMotion } from "../../../services/theme/background-service";

export type FallFlow = "idle" | "flowing" | "paused" | "done";

export interface PaperFallProps {
  flow?: FallFlow;
  /** Current speed in MB/s; drives how many sheets fall, and how fast, while flowing. */
  speed?: number;
}

/** The copy colours, in order; a sheet's carbon copy takes the next colour. Mirrors the copy-* tokens. */
const COPY_COLORS = {
  light: ["#EF5A43", "#2F5BEA", "#0FA3A3", "#F2A91D", "#9B4DCA", "#3FA34D"],
  dark: ["#FF6F59", "#5B7FFF", "#22BDBD", "#F7B731", "#B06BE0", "#52BE61"],
} as const;

/** Sprites are drawn once at this width (px) and scaled per sheet. */
const SPRITE_SIZE = 34;
const SPRITE_PAD = 12;

/** One pre-drawn sheet per colour, its soft shadow included: the costly blur happens once, not every frame. */
function sheetSprites(theme: "light" | "dark", colors: readonly string[], size = SPRITE_SIZE, scale = 1): HTMLCanvasElement[] {
  const paper = theme === "light" ? "#FFFDF8" : "#24222F";
  const lines = theme === "light" ? "rgba(29,27,46,0.12)" : "rgba(244,241,250,0.14)";
  const shadow = theme === "light" ? "rgba(29,27,46,0.16)" : "rgba(0,0,0,0.45)";
  const w = size;
  const h = w * 1.3;
  const pad = SPRITE_PAD * (size / SPRITE_SIZE);
  return colors.map((color) => {
    const sprite = document.createElement("canvas");
    sprite.width = (w + pad * 2) * scale;
    sprite.height = (h + pad * 2) * scale;
    const c = sprite.getContext("2d");
    if (!c) return sprite;
    c.scale(scale, scale);
    c.translate(pad, pad);
    c.shadowColor = shadow;
    c.shadowBlur = 8 * (size / SPRITE_SIZE) * scale;
    c.shadowOffsetY = 3 * (size / SPRITE_SIZE) * scale;
    c.fillStyle = paper;
    c.beginPath();
    c.roundRect(0, 0, w, h, w * 0.12);
    c.fill();
    c.shadowColor = "transparent";
    c.fillStyle = color;
    c.fillRect(0, 0, w, h * 0.12);
    c.fillStyle = lines;
    const thickness = size > SPRITE_SIZE ? w * 0.035 : w * 0.07;
    for (let line = 0; line < 3; line++) c.fillRect(w * 0.18, h * 0.3 + line * h * 0.18, w * (line === 2 ? 0.36 : 0.64), thickness);
    return sprite;
  });
}

function placeSprite(context: CanvasRenderingContext2D, sprite: HTMLCanvasElement | undefined, x: number, y: number, scale: number, rotation: number, opacity: number) {
  if (!sprite) return;
  const cos = Math.cos(rotation) * scale;
  const sin = Math.sin(rotation) * scale;
  context.setTransform(cos, sin, -sin, cos, x, y);
  context.globalAlpha = opacity;
  context.drawImage(sprite, -sprite.width / 2, -sprite.height / 2);
}

/** Big sprites for the still scene are drawn at this width (px), sharp at the screen's resolution. */
const STILL_SPRITE_SIZE = 150;

/**
 * The still background: a composed scene, not a frozen frame. A gentle stream of sheets runs down the right
 * side, each peeling off its carbon copy in the next colour and growing as it falls, into a fanned stack in
 * the bottom-right corner. Drawn once.
 */
function drawStill(context: CanvasRenderingContext2D, width: number, height: number, theme: "light" | "dark", colors: readonly string[], ratio: number) {
  const sprites = sheetSprites(theme, colors, STILL_SPRITE_SIZE, ratio);
  const alpha = theme === "light" ? 0.9 : 0.7;
  const unit = (sheetWidth: number) => sheetWidth / (STILL_SPRITE_SIZE * ratio);
  context.clearRect(0, 0, width, height);
  const count = 11;
  for (let index = 0; index < count; index++) {
    const t = index / (count - 1);
    const x = width * (0.7 + 0.2 * t) + Math.sin(t * 3.4) * 36 * ratio;
    const y = height * (0.04 + 0.74 * t);
    const size = (14 + 26 * t) * ratio;
    const rotation = Math.sin(index * 1.7) * 0.28;
    const color = index % colors.length;
    const peel = (10 + 26 * t) * ratio;
    placeSprite(context, sprites[(color + 1) % sprites.length], x + peel, y + peel * 0.3, unit(size), rotation + 0.22, alpha * 0.75);
    placeSprite(context, sprites[color], x, y, unit(size), rotation, alpha);
  }
  // The fanned stack: three large sheets, the top one tomato, the copies behind it.
  const stack = [
    { color: 2, dx: -70, dy: 26, rotation: -0.26 },
    { color: 3, dx: -36, dy: 12, rotation: -0.13 },
    { color: 0, dx: 0, dy: 0, rotation: 0.02 },
  ];
  for (const sheet of stack) {
    placeSprite(context, sprites[sheet.color], width - 70 * ratio + sheet.dx * ratio, height - 30 * ratio + sheet.dy * ratio, unit(130 * ratio), sheet.rotation, alpha);
  }
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.globalAlpha = 1;
}

interface Sheet {
  x: number;
  phase: number;
  pace: number;
  size: number;
  color: number;
  spin: number;
}

/** The moving canvas is drawn at this share of the window's size and scaled up: the sheets are soft, and a
 *  quarter of the pixels is a quarter of the drawing and of the upload to the GPU every frame. */
const MOVING_SCALE = 0.5;

/**
 * Paper Fall (design/motion.md): sheets drift down the desk and, halfway, each peels off a carbon copy in
 * the next colour. It shows copying and follows the transfer.
 *
 * Moving: pre-drawn sprites on a half-resolution canvas, woken by a timer only when a frame is due: 24 a
 * second in front, 8 behind other windows, none while hidden. (CSS animations and a bare
 * requestAnimationFrame loop both run at the screen's rate, 165 times a second on a 165 Hz screen.)
 * Still, or reduced motion: a composed scene drawn once.
 */
export function PaperFall({ flow = "idle", speed = 0 }: PaperFallProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const reduce = useReducedMotion() ?? false;
  const still = useBackgroundMotion() === "still" || reduce;
  const theme = useTheme();

  useEffect(() => {
    const element = canvas.current;
    const context = element?.getContext("2d");
    if (!element || !context) return;
    const colors = COPY_COLORS[theme];

    if (still) {
      // Drawn once, so it can be sharp: the screen's full resolution.
      const ratio = Math.min(window.devicePixelRatio || 1, 2);
      const paint = () => {
        element.width = window.innerWidth * ratio;
        element.height = window.innerHeight * ratio;
        drawStill(context, element.width, element.height, theme, colors, ratio);
      };
      paint();
      window.addEventListener("resize", paint);
      return () => window.removeEventListener("resize", paint);
    }

    let width = 0;
    let height = 0;
    const resize = () => {
      width = element.width = Math.round(window.innerWidth * MOVING_SCALE);
      height = element.height = Math.round(window.innerHeight * MOVING_SCALE);
    };
    resize();
    window.addEventListener("resize", resize);

    const live = flow === "flowing";
    const count = live ? Math.min(MOTION.background.sheetsMax, MOTION.background.sheetsIdle + speed / 2) : MOTION.background.sheetsIdle;
    let seed = 11;
    const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    const sheets: Sheet[] = Array.from({ length: Math.round(count) }, (_, index) => ({
      x: 0.04 + random() * 0.9,
      phase: random(),
      pace: 0.7 + random() * 0.6,
      size: 18 + random() * 16,
      color: index % 6,
      spin: (random() - 0.5) * 2,
    }));
    const alpha = theme === "light" ? 0.8 : 0.55;
    // Seconds for one fall: faster while a transfer runs, still when paused.
    const fall = flow === "paused" ? Infinity : live ? Math.max(6, MOTION.background.fallSeconds - speed / 4) : MOTION.background.fallSeconds;
    const sprites = sheetSprites(theme, colors, SPRITE_SIZE * MOVING_SCALE);
    const k = MOVING_SCALE;

    const draw = (time: number) => {
      context.setTransform(1, 0, 0, 1, 0, 0);
      context.clearRect(0, 0, width, height);
      const seconds = time / 1000;
      for (const sheet of sheets) {
        const progress = Number.isFinite(fall) ? (sheet.phase + (seconds * sheet.pace) / fall) % 1 : sheet.phase;
        const y = (-60 + progress * (window.innerHeight + 120)) * k;
        const x = (sheet.x * window.innerWidth + Math.sin(seconds * 0.7 + sheet.phase * 10) * 22) * k;
        const rotation = Math.sin(seconds * 0.5 + sheet.phase * 6) * 0.25 * sheet.spin;
        const scale = sheet.size / SPRITE_SIZE;
        // Past the middle of the desk the carbon copy peels off, in the next colour.
        const copied = Math.max(0, Math.min(1, (progress - 0.45) * 4));
        if (copied > 0) {
          placeSprite(context, sprites[(sheet.color + 1) % sprites.length], x + copied * 54 * k, y + copied * 14 * k, scale, rotation + copied * 0.3, alpha * 0.8 * copied);
        }
        placeSprite(context, sprites[sheet.color], x, y, scale, rotation, flow === "done" ? alpha * 0.6 : alpha);
      }
      context.setTransform(1, 0, 0, 1, 0, 0);
      context.globalAlpha = 1;
    };

    let frame = 0;
    let timer = 0;
    const schedule = () => {
      const interval = 1000 / (document.hasFocus() ? MOTION.background.fpsCap : MOTION.background.fpsBehind);
      timer = window.setTimeout(() => {
        frame = requestAnimationFrame((time) => {
          if (!document.hidden) draw(time);
          schedule();
        });
      }, interval);
    };
    draw(6000);
    schedule();
    return () => {
      window.clearTimeout(timer);
      cancelAnimationFrame(frame);
      window.removeEventListener("resize", resize);
    };
  }, [flow, speed, still, theme]);

  return (
    <div aria-hidden className="pointer-events-none fixed inset-0 -z-10 overflow-hidden">
      <canvas ref={canvas} data-background className="absolute inset-0 h-full w-full" />
    </div>
  );
}
