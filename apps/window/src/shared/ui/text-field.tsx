import { useState, type Ref } from "react";

interface TextFieldProps {
  label: string;
  value: string;
  inputRef?: Ref<HTMLInputElement>;
  /** `null` — правка закончена. */
  onDraft?: (value: string | null) => void;
  onChange: (value: string) => void;
}

/** Сохраняет по Enter или уходу из поля. Пустое возвращает прежним. */
export function TextField({ label, value, inputRef, onDraft, onChange }: TextFieldProps) {
  const [draft, setDraft] = useState<string | null>(null);
  const edit = (next: string | null) => {
    setDraft(next);
    onDraft?.(next);
  };
  const save = () => {
    const next = draft?.trim();
    if (next && next !== value) onChange(next);
    edit(null);
  };

  return (
    <input
      ref={inputRef}
      value={draft ?? value}
      maxLength={120}
      aria-label={label}
      spellCheck={false}
      onChange={(event) => edit(event.target.value)}
      onBlur={save}
      onKeyDown={(event) => {
        if (event.key === "Enter") event.currentTarget.blur();
      }}
      className="h-11 w-full rounded-xl bg-raised px-4 text-sm select-text"
    />
  );
}
