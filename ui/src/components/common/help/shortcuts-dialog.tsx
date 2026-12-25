import { SHORTCUT_GROUPS } from "../../../constants/ui/shortcuts";
import { useHelpStore } from "../../../stores/common/help-store";
import { InfoDialog } from "../feedback/info-dialog";

/** Every keyboard shortcut; F1 opens it from anywhere. */
export function ShortcutsDialog() {
  const { open, hide } = useHelpStore();
  return (
    <InfoDialog open={open} onClose={hide} title="Keyboard shortcuts" text="Tab goes from control to control; Enter or Space presses it.">
      <div className="flex flex-col gap-4">
        {SHORTCUT_GROUPS.map(({ place, shortcuts }) => (
          <section key={place} aria-label={place}>
            <h3 className="eyebrow">{place}</h3>
            <dl className="mt-1 divide-y divide-line text-[13.5px]">
              {shortcuts.map(({ keys, does }) => (
                <div key={keys} className="flex justify-between gap-4 py-1.5">
                  <dt>{does}</dt>
                  <dd><kbd className="rounded-md border border-line px-1.5 py-0.5 font-sans text-[12px] font-semibold">{keys}</kbd></dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
    </InfoDialog>
  );
}
