import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { useHovered } from "./use-hovered";

function Probe() {
  const [hovered, hover] = useHovered();
  return <p {...hover}>{hovered ? "over" : "away"}</p>;
}

it("ends when the window is minimized under the pointer, and starts again with the next move", () => {
  render(<Probe />);
  fireEvent.pointerMove(screen.getByText("away"));
  expect(screen.getByText("over")).toBeInTheDocument();
  fireEvent.blur(window);
  expect(screen.getByText("away")).toBeInTheDocument();
  fireEvent.pointerMove(screen.getByText("away"));
  fireEvent.pointerLeave(screen.getByText("over"));
  expect(screen.getByText("away")).toBeInTheDocument();
});
