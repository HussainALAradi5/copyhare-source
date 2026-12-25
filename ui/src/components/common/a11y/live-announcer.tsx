import { useAnnouncerStore } from "../../../stores/common/announcer-store";

/** The live regions `announce` writes to; rendered once in the app shell. */
export function LiveAnnouncer() {
  const { polite, assertive } = useAnnouncerStore();
  return (
    <>
      <div role="status" aria-live="polite" aria-atomic="true" className="sr-only" data-testid="live-polite">
        {polite}
      </div>
      <div role="alert" aria-live="assertive" aria-atomic="true" className="sr-only" data-testid="live-assertive">
        {assertive}
      </div>
    </>
  );
}
