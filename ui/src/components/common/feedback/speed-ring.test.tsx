import { act, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { LiveAnnouncer } from "../a11y/live-announcer";
import { SpeedRing } from "./speed-ring";

describe("SpeedRing", () => {
  it("shows the percent, speed, and detail, and announces each 10 % step", async () => {
    const { rerender } = render(
      <>
        <SpeedRing value={0.04} label="Sending to AYN Thor" speed="31.4 MB/s" detail="9 min left" />
        <LiveAnnouncer />
      </>,
    );
    const bar = screen.getByRole("progressbar", { name: "Sending to AYN Thor" });
    expect(bar).toHaveAttribute("aria-valuenow", "4");
    expect(bar).toHaveAttribute("aria-valuetext", "4 percent, 31.4 MB/s, 9 min left");
    expect(bar).toHaveTextContent("4%31.4 MB/s9 min left");

    await act(async () => {
      rerender(
        <>
          <SpeedRing value={0.12} label="Sending to AYN Thor" />
          <LiveAnnouncer />
        </>,
      );
    });
    expect(screen.getByTestId("live-polite")).toHaveTextContent("Sending to AYN Thor: 12 percent");
  });
});
