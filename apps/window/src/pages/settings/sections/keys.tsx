import { Hint } from "@/shared/ui/hint";
import { KeyButton } from "@/shared/ui/key-button";

import type { SectionProps } from "./types";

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
    </>
  );
}
