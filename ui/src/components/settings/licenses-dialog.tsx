import licenses from "../../constants/common/licenses.json";
import { Button } from "../common/button/button";
import { InfoDialog } from "../common/feedback/info-dialog";

/** The free software CopyHare is made with; the list comes from `npm run licenses`. */
export function LicensesDialog({ open, onClose, onReadAll }: { open: boolean; onClose: () => void; onReadAll: () => void }) {
  return (
    <InfoDialog open={open} onClose={onClose} title="Licenses" text="CopyHare is made with this free software.">
      <Button className="mb-3" onClick={onReadAll}>Read every license</Button>
      <ul className="divide-y divide-line text-[13px]">
        {licenses.map(({ name, version, license }) => (
          <li key={`${name} ${version}`} className="flex flex-wrap justify-between gap-x-4 py-1.5">
            <span data-selectable>
              {name} <span className="text-muted">{version}</span>
            </span>
            <span className="text-muted">{license}</span>
          </li>
        ))}
      </ul>
    </InfoDialog>
  );
}
