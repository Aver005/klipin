import { commands } from "@/shared/api";
import { Choice } from "@/shared/ui/choice";
import { Hint } from "@/shared/ui/hint";
import { Section } from "@/shared/ui/section";
import { Switch } from "@/shared/ui/switch";
import { TextButton } from "@/shared/ui/text-button";

import { ClipName } from "./clip-name";
import type { SectionProps } from "./types";

const USUAL = [
  { value: 30, label: "30 сек" },
  { value: 45, label: "45 сек" },
  { value: 60, label: "1 мин" },
  { value: 90, label: "1,5 мин" },
];

const LONGEST = [
  { value: 60, label: "1 мин" },
  { value: 90, label: "1,5 мин" },
  { value: 120, label: "2 мин" },
  { value: 180, label: "3 мин" },
];

export function Clips({ settings, onChange, onAct, onChooseFolder }: SectionProps) {
  const { folder, splitByGame, clipSeconds, longestClipSeconds } = settings;

  return (
    <>
      <Section
        title="Куда сохранять"
        action={
          <TextButton onClick={() => onAct(() => commands.openPlace("clips"))}>
            Открыть папку
          </TextButton>
        }
      >
        <div className="flex items-center gap-3 rounded-xl bg-raised py-1.5 pr-1.5 pl-4">
          <p className="min-w-0 flex-1 truncate text-sm select-text" title={folder}>
            {folder}
          </p>
          <button
            type="button"
            onClick={onChooseFolder}
            className="h-8 rounded-lg bg-amber px-4 text-sm font-semibold text-on-amber transition-opacity hover:opacity-90"
          >
            Изменить
          </button>
        </div>
      </Section>
      <Switch
        label="Отдельная папка для каждой игры"
        checked={splitByGame}
        onChange={(on) => onChange({ splitByGame: on })}
      />
      <ClipName settings={settings} onChange={(nameTemplate) => onChange({ nameTemplate })} />
      <Switch
        label="Не повторять прошлый клип"
        hint="Новый начнётся не раньше, чем закончился предыдущий. Выключи, если хочешь полную длину каждый раз."
        checked={settings.continueLast}
        onChange={(continueLast) => onChange({ continueLast })}
      />
      <Section title="Обычный клип">
        <Choice
          label="Обычный клип"
          options={USUAL}
          value={clipSeconds}
          onChange={(value) =>
            onChange({
              clipSeconds: value,
              longestClipSeconds: Math.max(value, longestClipSeconds),
            })
          }
        />
        <Hint>
          Столько сохранится, если рядом не было ни меток, ни убийств, ни громких моментов.
        </Hint>
      </Section>
      <Section title="Предел для растянутого">
        <Choice
          label="Предел для растянутого"
          options={LONGEST.filter((option) => option.value >= clipSeconds)}
          value={longestClipSeconds}
          onChange={(value) => onChange({ longestClipSeconds: value })}
        />
        <Hint>
          Если убийства или громкие моменты шли цепочкой, клип растянется, но не дальше. На твои
          метки предел не действует.
        </Hint>
      </Section>
    </>
  );
}
