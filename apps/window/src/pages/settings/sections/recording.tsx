import type { Screen } from "@/shared/api";
import { Choice, type Option } from "@/shared/ui/choice";
import { Hint } from "@/shared/ui/hint";
import { Section } from "@/shared/ui/section";
import { TextField } from "@/shared/ui/text-field";

import type { SectionProps } from "./types";

const QUALITY = [
  { value: 27, label: "Компактно" },
  { value: 23, label: "Отлично" },
  { value: 19, label: "Максимум" },
];
const GAME_FPS = [
  { value: 60, label: "60 кадров" },
  { value: 120, label: "120 кадров" },
];
const DESKTOP_FPS = [
  { value: 30, label: "30 кадров" },
  { value: 60, label: "60 кадров" },
];
const MEMORY = [
  { value: 180, label: "3 минуты" },
  { value: 300, label: "5 минут" },
  { value: 600, label: "10 минут" },
];

const screenOptions = (screens: Screen[]): Option<number | null>[] =>
  screens.map(({ width, height, primary }, index) => ({
    value: primary ? null : index,
    label: `${primary ? "Главный" : `Монитор ${index + 1}`}, ${width}×${height}`,
  }));

export function Recording({ settings, screens, onChange }: SectionProps) {
  return (
    <>
      <Hint>
        Любая правка здесь начинает запись заново: последние минуты в памяти забудутся. Клипы на
        диске останутся.
      </Hint>
      <Section title="Качество">
        <Choice
          label="Качество"
          options={QUALITY}
          value={settings.quality}
          onChange={(quality) => onChange({ quality })}
        />
        <Hint>«Отлично» на глаз не отличить от игры. «Максимум» заметно тяжелее.</Hint>
      </Section>
      <Section title="В игре">
        <Choice
          label="Кадров в игре"
          options={GAME_FPS}
          value={settings.gameFps}
          onChange={(gameFps) => onChange({ gameFps })}
        />
      </Section>
      <Section title="На рабочем столе">
        <Choice
          label="Кадров на рабочем столе"
          options={DESKTOP_FPS}
          value={settings.desktopFps}
          onChange={(desktopFps) => onChange({ desktopFps })}
        />
      </Section>
      <Section title="Сколько помнить">
        <Choice
          label="Сколько помнить"
          options={MEMORY}
          value={settings.memorySeconds}
          onChange={(memorySeconds) => onChange({ memorySeconds })}
        />
        <Hint>Дольше — больше оперативной памяти. В игре минута занимает до 200 МБ.</Hint>
      </Section>
      {screens.length > 1 && (
        <Section title="Какой монитор">
          <Choice
            label="Какой монитор"
            options={screenOptions(screens)}
            value={settings.screen}
            onChange={(screen) => onChange({ screen })}
          />
        </Section>
      )}
      <Section title="Голоса отдельной дорожкой">
        <TextField
          label="Программа для разговоров"
          value={settings.voiceApp}
          onChange={(voiceApp) => onChange({ voiceApp })}
        />
        <Hint>
          Файл программы, где ты разговариваешь. На монтаже её звук можно убрать, не трогая игру.
        </Hint>
      </Section>
    </>
  );
}
