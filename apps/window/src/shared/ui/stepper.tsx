import { Minus, Plus } from "lucide-react";

import { plural } from "@/shared/lib/plural";

interface StepperProps {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  unit: [string, string, string];
  onChange: (value: number) => void;
}

const BUTTON =
  "grid size-9 place-items-center rounded-lg text-dim transition-colors hover:bg-ink/8 hover:text-ink disabled:pointer-events-none disabled:opacity-35";

export function Stepper({ label, value, min, max, step = 1, unit, onChange }: StepperProps) {
  const change = (by: number) => onChange(Math.min(max, Math.max(min, value + by)));

  return (
    <div className="flex items-center justify-between gap-6">
      <span className="text-sm">{label}</span>
      <div className="flex shrink-0 items-center rounded-xl bg-raised p-1">
        <button
          type="button"
          aria-label={`${label}: меньше`}
          disabled={value <= min}
          onClick={() => change(-step)}
          className={BUTTON}
        >
          <Minus className="size-4" />
        </button>
        <output className="w-26 text-center text-sm tabular-nums">{plural(value, unit)}</output>
        <button
          type="button"
          aria-label={`${label}: больше`}
          disabled={value >= max}
          onClick={() => change(step)}
          className={BUTTON}
        >
          <Plus className="size-4" />
        </button>
      </div>
    </div>
  );
}
