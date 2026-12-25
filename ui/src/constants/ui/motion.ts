import tokens from "../../../design/tokens.json";

type Bezier = [number, number, number, number];

const ms = (text: string) => Number.parseFloat(text) / 1000;
const bezier = (text: string): Bezier => {
  const numbers = text.match(/-?\d*\.?\d+/g)?.map(Number) ?? [0.2, 0, 0, 1];
  return [numbers[0] ?? 0.2, numbers[1] ?? 0, numbers[2] ?? 0, numbers[3] ?? 1];
};
const m = tokens.motion;

/** Motion tokens for Motion components, in seconds and bezier arrays, from `design/tokens.json`. */
export const MOTION = {
  duration: {
    instant: ms(m.duration.instant.$value),
    fast: ms(m.duration.fast.$value),
    base: ms(m.duration.base.$value),
    slow: ms(m.duration.slow.$value),
    page: ms(m.duration.page.$value),
  },
  ease: {
    standard: bezier(m.easing.standard.$value),
    enter: bezier(m.easing.enter.$value),
    exit: bezier(m.easing.exit.$value),
    silk: bezier(m.easing.silk.$value),
  },
  spring: {
    gentle: { type: "spring", ...m.spring.gentle.$value },
    press: { type: "spring", ...m.spring.press.$value },
  },
  distance: {
    lift: Number.parseFloat(m.distance.lift.$value),
    slide: Number.parseFloat(m.distance.slide.$value),
    page: Number.parseFloat(m.distance.page.$value),
  },
  stagger: { list: ms(m.stagger.list.$value), letters: ms(m.stagger.letters.$value) },
  /** Only the first rows of a list are staggered; the rest appear with them. */
  staggerLimit: 10,
  background: {
    fpsCap: m.background["fps-cap"].$value,
    fpsBehind: m.background["fps-behind"].$value,
    sheetsIdle: m.background["sheets-idle"].$value,
    sheetsMax: m.background["sheets-max"].$value,
    fallSeconds: m.background["fall-seconds"].$value,
  },
} as const;
