import { readableKeys, useKeyCapture } from "@/shared/lib/use-key-capture";

interface KeyButtonProps {
  label: string;
  hint: string;
  keys: string;
  onChange: (keys: string) => void;
}

export function KeyButton({ label, hint, keys, onChange }: KeyButtonProps) {
  const { waiting, start } = useKeyCapture(onChange);

  return (
    <div className="flex items-center justify-between gap-6">
      <div className="space-y-1">
        <p className="font-semibold tracking-tight">{label}</p>
        <p className="max-w-[48ch] text-sm leading-relaxed text-dim">{hint}</p>
      </div>
      <button
        type="button"
        aria-label={`${label}: ${readableKeys(keys)}, изменить`}
        data-waiting={waiting}
        onClick={start}
        className="h-11 min-w-44 shrink-0 rounded-xl bg-raised px-4 text-sm font-medium transition-colors hover:bg-ink/13 data-[waiting=true]:text-amber data-[waiting=true]:ring-2 data-[waiting=true]:ring-amber"
      >
        {waiting ? "Нажми клавишу…" : readableKeys(keys)}
      </button>
    </div>
  );
}
