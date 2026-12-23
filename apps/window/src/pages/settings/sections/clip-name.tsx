import type { Settings } from "@/shared/api";
import { Section } from "@/shared/ui/section";
import { TextButton } from "@/shared/ui/text-button";
import { TextField } from "@/shared/ui/text-field";

import { USUAL_TEMPLATE, useClipName } from "./use-clip-name";

interface ClipNameProps {
  settings: Settings;
  onChange: (template: string) => void;
}

const PIECES = ["{игра}", "{дата}", "{время}"];

export function ClipName({ settings, onChange }: ClipNameProps) {
  const { input, example, setDraft, insert } = useClipName(settings);
  const changed = settings.nameTemplate !== USUAL_TEMPLATE;

  return (
    <Section
      title="Как называть"
      action={
        changed && <TextButton onClick={() => onChange(USUAL_TEMPLATE)}>Вернуть обычное</TextButton>
      }
    >
      <TextField
        label="Как называть"
        value={settings.nameTemplate}
        inputRef={input}
        onDraft={setDraft}
        onChange={onChange}
      />
      <div className="flex items-center gap-1.5 text-sm">
        <span className="text-dim">Вставить:</span>
        {PIECES.map((piece) => (
          <button
            key={piece}
            type="button"
            // Поле не должно потерять курсор: вставляем туда, где он стоит.
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => insert(piece)}
            className="rounded-md px-2 py-1 text-ink transition-colors hover:bg-raised"
          >
            {piece}
          </button>
        ))}
      </div>
      <p className="text-sm break-all text-dim select-text">{example}</p>
    </Section>
  );
}
