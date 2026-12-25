import { useUpdatesStore } from "../../stores/updates/updates-store";
import { Button } from "../common/button/button";
import { UpdateActions } from "./update-actions";
import { WhatsNew } from "./whats-new";

const LINE = "flex flex-wrap items-center justify-between gap-x-6 gap-y-2 border-b border-line bg-surface px-6 py-2";

/** One quiet line over the page: a newer version is there, until Later; or one came by itself, until Close. */
export function UpdateLine() {
  const { ready, installed, later, installing, postpone, closeInstalled } = useUpdatesStore();
  if (!ready || later === ready.version) {
    if (!installed) return null;
    return (
      <aside aria-label="Updated" className={LINE}>
        <p role="status" className="font-medium">CopyHare was updated to {installed.version}</p>
        <div className="flex flex-wrap items-center gap-2">
          <WhatsNew update={installed} />
          <Button onClick={() => void closeInstalled()}>Close</Button>
        </div>
      </aside>
    );
  }
  return (
    <aside aria-label="New version" className={LINE}>
      <p role="status" className="font-medium">CopyHare {ready.version} is ready</p>
      <div className="flex flex-wrap items-center gap-2">
        <UpdateActions update={ready} />
        {!installing && <Button onClick={postpone}>Later</Button>}
      </div>
    </aside>
  );
}
