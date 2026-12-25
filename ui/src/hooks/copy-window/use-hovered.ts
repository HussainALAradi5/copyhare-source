import { useEffect, useMemo, useState } from "react";

/** Whether the pointer is over an element. Minimizing sends no "leave", so losing the focus ends it too; the next move starts it again. */
export function useHovered() {
  const [hovered, setHovered] = useState(false);
  useEffect(() => {
    const left = () => setHovered(false);
    window.addEventListener("blur", left);
    return () => window.removeEventListener("blur", left);
  }, []);
  const handlers = useMemo(() => ({ onPointerMove: () => setHovered(true), onPointerLeave: () => setHovered(false) }), []);
  return [hovered, handlers] as const;
}
