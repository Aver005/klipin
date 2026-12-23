import { Choice } from "@/shared/ui/choice";
import { Hint } from "@/shared/ui/hint";
import { KeyButton } from "@/shared/ui/key-button";
import { Section } from "@/shared/ui/section";

import type { SectionProps } from "./types";

const VOLUMES = [
  { value: 0, label: "Без звука" },
  { value: 25, label: "Тихо" },
  { value: 50, label: "Обычно" },
  { value: 100, label: "Громко" },
];

export function Keys({ settings, onChange }: SectionProps) {
  return (
    <>
      <KeyButton
        label="Сохранить клип"
        hint="Последний момент окажется в папке. Сигнал прозвучит, когда файл уже на диске."
        keys={settings.saveKey}
        onChange={(saveKey) => onChange({ saveKey })}
      />
      <KeyButton
        label="Поставить метку"
        hint="Следующий клип начнётся чуть раньше первой метки и дойдёт до сохранения целиком."
        keys={settings.markKey}
        onChange={(markKey) => onChange({ markKey })}
      />
      <Hint>Клавиши работают поверх игры и не отнимаются у других программ.</Hint>
      <Section title="Сигналы">
        <Choice
          label="Сигналы"
          options={VOLUMES}
          value={settings.soundVolume}
          onChange={(soundVolume) => onChange({ soundVolume })}
        />
        <Hint>Сигнал о поломке слышен всегда, даже если остальные выключены.</Hint>
      </Section>
    </>
  );
}
