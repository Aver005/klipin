import { Hint } from "@/shared/ui/hint";
import { Section } from "@/shared/ui/section";
import { Switch } from "@/shared/ui/switch";
import { TextButton } from "@/shared/ui/text-button";

import type { SectionProps } from "./types";

export function Program({ autostart, onAutostart, onOpen }: SectionProps) {
  return (
    <>
      <Switch
        label="Запускать вместе с Windows"
        hint="Иначе после перезагрузки моменты не сохранятся, пока не запустишь Клипин сам."
        checked={autostart}
        onChange={onAutostart}
      />
      <Section
        title="Журнал"
        action={<TextButton onClick={() => onOpen("log")}>Открыть папку</TextButton>}
      >
        <Hint>
          Если что-то пошло не так, ответ в файле klipin.log. Пауза и выход — в значке возле часов.
        </Hint>
      </Section>
    </>
  );
}
