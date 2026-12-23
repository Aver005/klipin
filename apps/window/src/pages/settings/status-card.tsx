import type { Status } from "@/shared/api";
import { formatTime } from "@/shared/lib/format-time";
import { TextButton } from "@/shared/ui/text-button";

interface StatusCardProps {
  status: Status | null | undefined;
  onTurnOn: () => void;
}

export function StatusCard({ status, onTurnOn }: StatusCardProps) {
  if (status === undefined) return <div className="h-24" />;
  if (status === null) {
    return (
      <div className="space-y-1 text-sm">
        <p className="font-medium">Запись не идёт</p>
        <TextButton onClick={onTurnOn}>Включить</TextButton>
      </div>
    );
  }

  return (
    <div className="space-y-1.5 text-sm" aria-live="polite">
      <p className="flex items-center gap-2 font-medium">
        <span
          data-trouble={status.trouble !== null}
          className="size-2 shrink-0 rounded-full bg-done data-[trouble=true]:bg-trouble"
        />
        <span className="truncate">{status.game ?? "Рабочий стол"}</span>
      </p>
      {status.trouble && <p className="text-trouble">{status.trouble}</p>}
      <p className="text-dim tabular-nums">
        {status.width}×{status.height}, {status.fps} к/с
      </p>
      <p className="text-dim tabular-nums">
        В памяти {formatTime(status.heldSeconds)}, {status.memoryMb} МБ
      </p>
      {status.marked && <p className="text-amber">Стоит метка</p>}
    </div>
  );
}
