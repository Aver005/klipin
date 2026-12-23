import { Plus, X } from "lucide-react";
import { useId, useRef } from "react";

import type { Sound } from "@/shared/api";
import { Section } from "@/shared/ui/section";

interface SoundPickerProps {
  title: string;
  sounds: Sound[];
  value: string;
  onPick: (id: string) => void;
  adding: boolean;
  onAdd: () => void;
  onRemove: (id: string) => void;
}

/** Щелчок выбирает звук и сразу его играет. */
export function SoundPicker({
  title,
  sounds,
  value,
  adding,
  onPick,
  onAdd,
  onRemove,
}: SoundPickerProps) {
  const name = useId();
  const addButton = useRef<HTMLButtonElement>(null);

  // Кнопка исчезнет вместе со звуком, поэтому курсор клавиатуры переводим на соседнюю.
  const remove = (id: string) => {
    addButton.current?.focus();
    onRemove(id);
  };

  return (
    <Section title={title}>
      <div role="group" aria-label={title} className="flex flex-wrap gap-1.5">
        {sounds.map((sound) => (
          <div
            key={sound.id}
            className="flex h-9 items-center rounded-lg bg-raised text-sm text-dim transition-colors hover:text-ink has-checked:bg-amber has-checked:font-medium has-checked:text-on-amber has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-amber"
          >
            <label className="flex h-full cursor-pointer items-center px-3">
              <input
                type="radio"
                name={name}
                className="sr-only"
                checked={sound.id === value}
                onChange={() => onPick(sound.id)}
                // Повторный щелчок по выбранному просто играет ещё раз.
                onClick={() => sound.id === value && onPick(sound.id)}
              />
              <span className="max-w-48 truncate">{sound.title}</span>
            </label>
            {sound.own && (
              <button
                type="button"
                aria-label={`Убрать звук «${sound.title}»`}
                onClick={() => remove(sound.id)}
                className="-ml-1.5 grid h-full w-7 place-items-center opacity-60 transition-opacity hover:opacity-100"
              >
                <X className="size-3.5" />
              </button>
            )}
          </div>
        ))}
        <button
          ref={addButton}
          type="button"
          disabled={adding}
          onClick={onAdd}
          className="flex h-9 items-center gap-1.5 rounded-lg px-3 text-sm font-medium text-amber transition-colors hover:bg-raised disabled:opacity-50"
        >
          <Plus className="size-4" />
          Свой файл
        </button>
      </div>
    </Section>
  );
}
