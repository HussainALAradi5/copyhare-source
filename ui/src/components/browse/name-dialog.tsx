import * as AlertDialog from "@radix-ui/react-alert-dialog";
import { useState } from "react";
import { Button } from "../common/button/button";

export interface NameDialogProps {
  open: boolean;
  title: string;
  initialName?: string;
  submitLabel?: string;
  /** Resolves to an error message to show inline (the typed name stays), or null when it worked. */
  onSubmit: (name: string) => Promise<string | null>;
  onClose: () => void;
}

/** Asks for a folder name; NAME_INVALID and NAME_TAKEN show under the field. */
export function NameDialog({ open, title, initialName = "", submitLabel = "Create", onSubmit, onClose }: NameDialogProps) {
  return (
    <AlertDialog.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className="fixed inset-0 z-40 bg-black/50 backdrop-blur-sm" />
        <AlertDialog.Content className="sheet fixed left-1/2 top-1/2 z-50 w-[min(420px,90vw)] -translate-x-1/2 -translate-y-1/2 rounded-lg p-6">
          {open && <NameForm title={title} initialName={initialName} submitLabel={submitLabel} onSubmit={onSubmit} onClose={onClose} />}
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}

function NameForm({ title, initialName, submitLabel, onSubmit, onClose }: Omit<NameDialogProps, "open"> & { initialName: string; submitLabel: string }) {
  const [name, setName] = useState(initialName);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  return (
    <form
      onSubmit={async (event) => {
        event.preventDefault();
        setBusy(true);
        const message = await onSubmit(name);
        setBusy(false);
        if (message) setError(message);
        else onClose();
      }}
    >
      <AlertDialog.Title className="font-display text-2xl font-bold">{title}</AlertDialog.Title>
      <AlertDialog.Description className="sr-only">Type a name, then press Enter.</AlertDialog.Description>
      <label className="mt-4 block text-[13px] text-muted" htmlFor="name-field">
        Name
      </label>
      <input
        id="name-field"
        autoFocus
        value={name}
        aria-invalid={error !== null}
        aria-describedby={error ? "name-error" : undefined}
        onChange={(event) => setName(event.target.value)}
        className="mt-1 w-full rounded-md border border-line bg-surface px-3 py-2 text-text outline-none focus:border-focus"
      />
      {error && (
        <p id="name-error" role="alert" className="mt-2 text-[13px] text-error">
          {error}
        </p>
      )}
      <div className="mt-6 flex justify-end gap-3">
        <AlertDialog.Cancel asChild>
          <Button>Cancel</Button>
        </AlertDialog.Cancel>
        <Button type="submit" variant="primary" working={busy} disabled={!name.trim()}>
          {submitLabel}
        </Button>
      </div>
    </form>
  );
}
