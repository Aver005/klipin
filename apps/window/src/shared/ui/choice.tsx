import { useId } from "react";

export interface Option<Value> {
  value: Value;
  label: string;
}

interface ChoiceProps<Value> {
  label: string;
  options: Option<Value>[];
  value: Value;
  onChange: (value: Value) => void;
}

/** Выбор одного из нескольких. Своё значение из файла настроек просто не подсвечено. */
export function Choice<Value extends string | number | null>({
  label,
  options,
  value,
  onChange,
}: ChoiceProps<Value>) {
  const name = useId();

  return (
    <div role="radiogroup" aria-label={label} className="flex rounded-xl bg-raised p-1">
      {options.map((option) => (
        <label
          key={option.label}
          className="grid h-9 flex-1 cursor-pointer place-items-center rounded-lg px-2 text-sm text-dim transition-colors hover:text-ink has-checked:bg-ink/13 has-checked:font-medium has-checked:text-ink has-focus-visible:outline-2 has-focus-visible:outline-amber"
        >
          <input
            type="radio"
            name={name}
            className="sr-only"
            checked={option.value === value}
            onChange={() => onChange(option.value)}
          />
          {option.label}
        </label>
      ))}
    </div>
  );
}
