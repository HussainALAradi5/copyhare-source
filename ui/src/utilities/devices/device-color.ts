/** The six copy colours (tokens `copy-*`), and the text or icon colour that reads on each fill. */
export const COPY_COLORS = ["red", "blue", "teal", "yellow", "purple", "green"] as const;
export type CopyColor = (typeof COPY_COLORS)[number];

const ON_COLOR: Record<CopyColor, "ink" | "white"> = { red: "ink", blue: "white", teal: "ink", yellow: "ink", purple: "white", green: "ink" };

/** A device keeps one colour everywhere: a stable hash of its serial picks it. */
export function deviceColor(serial: string): CopyColor {
  let hash = 0;
  for (const char of serial) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return COPY_COLORS[hash % COPY_COLORS.length] ?? "red";
}

/** CSS variables for an element tinted with a device's colour: `--hd-copy-tint` and `--hd-on-tint`. */
export function tintStyle(color: CopyColor): Record<string, string> {
  return { "--hd-copy-tint": `var(--hd-copy-${color})`, "--hd-on-tint": ON_COLOR[color] === "ink" ? "#1D1B2E" : "#FFFFFF" };
}
