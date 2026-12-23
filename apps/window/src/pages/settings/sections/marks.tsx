import { commands } from "@/shared/api";
import { Choice } from "@/shared/ui/choice";
import { Hint } from "@/shared/ui/hint";
import { Section } from "@/shared/ui/section";
import { Stepper } from "@/shared/ui/stepper";
import { Switch } from "@/shared/ui/switch";
import { TextButton } from "@/shared/ui/text-button";

import type { SectionProps } from "./types";

const ZEAL = [
  { value: 0, label: "Не ставить" },
  { value: 1, label: "Реже" },
  { value: 2, label: "Обычно" },
  { value: 3, label: "Чаще" },
];

export function Marks({ settings, onChange, onAct }: SectionProps) {
  return (
    <>
      <Section title="Запас перед меткой">
        <Stepper
          label="Начинать раньше на"
          value={settings.leadSeconds}
          min={0}
          max={60}
          unit={["секунду", "секунды", "секунд"]}
          onChange={(leadSeconds) => onChange({ leadSeconds })}
        />
        <Hint>Чтобы в клип попало то, что к моменту привело.</Hint>
      </Section>
      <Switch
        label="Убийства в CS2"
        hint="Игра сама сообщает о них, и клип растягивается до начала серии. После включения перезапусти CS2. Запись при переключении начнётся заново."
        checked={settings.cs2Kills}
        onChange={(cs2Kills) => onChange({ cs2Kills })}
      />
      <Section title="Громкие моменты">
        <Choice
          label="Громкие моменты"
          options={ZEAL}
          value={settings.loudMarks}
          onChange={(loudMarks) => onChange({ loudMarks })}
        />
        <Hint>
          Крик в микрофон, вопли друзей или взрыв растягивают клип, как убийства в CS2. Первые
          минуты в новой игре Клипин просто слушает, что для неё обычно.
        </Hint>
      </Section>
      <Section
        title="Черновики"
        action={
          <TextButton onClick={() => onAct(() => commands.openPlace("drafts"))}>
            Открыть папку
          </TextButton>
        }
      >
        <Hint>Сюда попадает то, что ты забыл сохранить сам.</Hint>
        <div className="space-y-2 pt-1">
          {settings.cs2Kills && (
            <Stepper
              label="Серия за раунд от"
              value={settings.draftKills}
              min={2}
              max={5}
              unit={["убийства", "убийств", "убийств"]}
              onChange={(draftKills) => onChange({ draftKills })}
            />
          )}
          <Stepper
            label="Метка без сохранения через"
            value={settings.forgetMinutes}
            min={10}
            max={120}
            step={10}
            unit={["минуту", "минуты", "минут"]}
            onChange={(forgetMinutes) => onChange({ forgetMinutes })}
          />
          <Stepper
            label="Убирать в корзину через"
            value={settings.draftDays}
            min={1}
            max={60}
            unit={["день", "дня", "дней"]}
            onChange={(draftDays) => onChange({ draftDays })}
          />
        </div>
      </Section>
    </>
  );
}
