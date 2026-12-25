import { savedChoice } from "../settings/saved-choice";

/** Paper Fall moving, or one still frame that costs nothing after it is drawn. */
export type BackgroundMotion = "moving" | "still";

export const BACKGROUND_STORAGE_KEY = "copyhare.background";

/** Moving unless the owner chose still. */
export const backgroundChoice = savedChoice<BackgroundMotion>(BACKGROUND_STORAGE_KEY, ["moving", "still"], "moving");

export const getBackgroundMotion = backgroundChoice.get;
export const setBackgroundMotion = backgroundChoice.set;
/** The current choice, re-rendering when it changes. */
export const useBackgroundMotion = backgroundChoice.use;
