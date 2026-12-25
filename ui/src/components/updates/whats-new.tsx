import { useState } from "react";
import type { UpdateDto } from "../../interfaces/dtos/updates/update-dtos";
import { Button } from "../common/button/button";
import { InfoDialog } from "../common/feedback/info-dialog";

/** The button What's new and its text; nothing for a version that says nothing about itself. */
export function WhatsNew({ update }: { update: UpdateDto }) {
  const [reading, setReading] = useState(false);
  const notes = update.notes.trim();
  if (!notes) return null;
  return (
    <>
      <Button onClick={() => setReading(true)}>What&apos;s new</Button>
      <InfoDialog open={reading} onClose={() => setReading(false)} title={`CopyHare ${update.version}`} text="What is new in this version.">
        <p data-selectable className="whitespace-pre-line text-[13px]">{notes}</p>
      </InfoDialog>
    </>
  );
}
