import { useEffect, useState } from "react";
import { EVENTS } from "../../config/events";
import { toAppError } from "../../services/common/app-error";
import { subscribe } from "../../services/common/event-subscriber";
import { messageFor, notify } from "../../services/feedback";
import { shellService } from "../../services/shell/shell-service";
import { useDevicesStore } from "../../stores/devices/devices-store";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { sendTargets } from "../../utilities/transfers/last-destination";

/** "Send with CopyHare" in Explorer opens the send sheet. While a sheet is open the request waits in the core,
 *  and devices are loaded first, so the sheet can suggest one. */
export function useOpenRequests() {
  const [round, setRound] = useState(0);
  const busy = useTransfersStore((s) => s.sheet !== null);
  const loaded = useDevicesStore((s) => s.loaded);

  useEffect(() => {
    const stop = subscribe(EVENTS.shell.openRequest, () => setRound((n) => n + 1));
    return () => void stop.then((fn) => fn());
  }, []);

  useEffect(() => {
    if (busy || !loaded) return;
    shellService.takeOpenRequest().then(
      (request) => {
        if (!request) return;
        const { sources, mode, missing, destination } = request;
        if (missing > 0) notify("info", sources.length === 0 ? "Those files are no longer there." : `${missing} of the selected items ${missing === 1 ? "is" : "are"} no longer there.`);
        if (sources.length === 0) return;
        const target = destination ?? sendTargets(useDevicesStore.getState().devices)[0]?.location;
        useTransfersStore.getState().openSheet({ sources, mode, destination: target });
      },
      (reason: unknown) => notify("error", messageFor(toAppError(reason))),
    );
  }, [round, busy, loaded]);
}
