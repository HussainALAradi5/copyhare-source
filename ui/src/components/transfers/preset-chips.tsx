import { useState } from "react";
import type { LibraryPresetDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { AppIcon } from "../common/icon/app-icon";

export interface PresetChipsProps {
  presets: LibraryPresetDto[];
  selectedId?: string;
  onPick: (preset: LibraryPresetDto) => void;
  /** Saves the current destination under a label. */
  onSave: (label: string) => void;
  onRename: (preset: LibraryPresetDto, label: string) => void;
  onDelete: (preset: LibraryPresetDto) => void;
  canSave: boolean;
}

const CHIP = "inline-flex min-h-8 items-center gap-1 rounded-full border px-3 text-[13px] transition-colors";
const TOOL = "grid size-8 cursor-pointer place-items-center rounded-full text-muted hover:bg-line hover:text-text";

/** Enter takes the name, Esc keeps things as they were. */
function NameBox({ start, onDone }: { start: string; onDone: (name: string | null) => void }) {
  const [name, setName] = useState(start);
  return (
    <form
      className="inline-flex"
      onSubmit={(event) => {
        event.preventDefault();
        onDone(name.trim() || null);
      }}
    >
      <input
        autoFocus
        aria-label="Preset name"
        maxLength={40}
        value={name}
        onChange={(e) => setName(e.target.value)}
        onFocus={(e) => e.target.select()}
        onKeyDown={(e) => e.key === "Escape" && (e.stopPropagation(), onDone(null))}
        className="h-8 w-36 rounded-full border border-line bg-transparent px-3 text-[13px]"
        placeholder="My games"
      />
    </form>
  );
}

/** A device's remembered destinations, most recent first, and "Save as preset". The chosen one can be renamed and deleted. */
export function PresetChips({ presets, selectedId, onPick, onSave, onRename, onDelete, canSave }: PresetChipsProps) {
  /** The preset whose name is being typed; "new" for one to save. */
  const [naming, setNaming] = useState<string | null>(null);
  return (
    <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Presets">
      {presets.map((preset) => {
        const selected = preset.id === selectedId;
        if (naming === preset.id) {
          return (
            <NameBox
              key={preset.id}
              start={preset.label}
              onDone={(name) => {
                setNaming(null);
                if (name && name !== preset.label) onRename(preset, name);
              }}
            />
          );
        }
        return (
          <span key={preset.id} className="inline-flex items-center">
            <button
              type="button"
              aria-pressed={selected}
              title={preset.destinationPath}
              onClick={() => onPick(preset)}
              className={`${CHIP} ${selected ? "brand-bg border-transparent" : "border-line hover:border-text"}`}
            >
              {preset.label}
            </button>
            {selected && (
              <>
                <button type="button" aria-label={`Rename ${preset.label}`} title="Rename" onClick={() => setNaming(preset.id)} className={TOOL}>
                  <AppIcon name="rename" size={14} />
                </button>
                <button type="button" aria-label={`Delete ${preset.label}`} title="Delete" onClick={() => onDelete(preset)} className={TOOL}>
                  <AppIcon name="delete" size={14} />
                </button>
              </>
            )}
          </span>
        );
      })}
      {canSave &&
        (naming === "new" ? (
          <NameBox
            start=""
            onDone={(name) => {
              setNaming(null);
              if (name) onSave(name);
            }}
          />
        ) : (
          <button type="button" onClick={() => setNaming("new")} className={`${CHIP} border-dashed border-line text-muted hover:text-text`}>
            <AppIcon name="plus" size={14} /> Save as preset
          </button>
        ))}
    </div>
  );
}
