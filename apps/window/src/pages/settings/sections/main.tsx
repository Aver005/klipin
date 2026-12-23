import { commands } from "@/shared/api";
import { Choice } from "@/shared/ui/choice";
import { Hint } from "@/shared/ui/hint";
import { Section } from "@/shared/ui/section";
import { Switch } from "@/shared/ui/switch";
import { TextButton } from "@/shared/ui/text-button";

import { AutostartSwitch } from "./autostart-switch";
import type { SectionProps } from "./types";

const SIDES = [
  { value: "left", label: "Слева" },
  { value: "right", label: "Справа" },
];

export function Main({ settings, autostart, onChange, onAct }: SectionProps) {
  const { notices, noticesRight } = settings;

  return (
    <>
      <AutostartSwitch autostart={autostart} onAct={onAct} />
      <Switch
        label="Уведомления поверх игры"
        hint="Маленькая плашка: клип сохранён, сколько он длится и весит. Мышь и игру не трогает."
        checked={notices}
        onChange={(on) => onChange({ notices: on })}
      />
      {notices && (
        <Section
          title="Где показывать"
          action={
            <TextButton onClick={() => onAct(() => commands.showNotice(noticesRight))}>
              Показать пример
            </TextButton>
          }
        >
          <Choice
            label="Где показывать"
            options={SIDES}
            value={noticesRight ? "right" : "left"}
            onChange={(side) => onChange({ noticesRight: side === "right" })}
          />
          <Hint>
            Плашка может попасть в следующий клип, если сохранять их один за другим. Не видно в
            игре? Включи в ней оконный режим без рамки.
          </Hint>
        </Section>
      )}
      <Section
        title="Журнал"
        action={
          <TextButton onClick={() => onAct(() => commands.openPlace("log"))}>
            Открыть папку
          </TextButton>
        }
      >
        <Hint>
          Если что-то пошло не так, ответ в файле klipin.log. Пауза и выход — в значке возле часов.
        </Hint>
      </Section>
    </>
  );
}
