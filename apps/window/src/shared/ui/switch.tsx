import type { ReactNode } from "react";

interface SwitchProps {
  label: string;
  hint?: ReactNode;
  checked: boolean;
  onChange: (on: boolean) => void;
}

export function Switch({ label, hint, checked, onChange }: SwitchProps) {
  return (
    <label className="flex cursor-pointer items-center justify-between gap-6">
      <span className="space-y-1">
        <span className="block font-semibold tracking-tight">{label}</span>
        {hint && (
          <span className="block max-w-[56ch] text-sm leading-relaxed text-dim">{hint}</span>
        )}
      </span>
      <input
        type="checkbox"
        role="switch"
        className="peer sr-only"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
      <span className="h-6.5 w-11 shrink-0 rounded-full bg-raised p-0.75 transition-colors peer-checked:bg-amber peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-amber after:block after:size-5 after:rounded-full after:bg-ink after:transition-transform after:ease-out-quick peer-checked:after:translate-x-4.5 peer-checked:after:bg-on-amber" />
    </label>
  );
}
