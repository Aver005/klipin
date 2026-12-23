import { useState } from "react";

import { commands, type Settings } from "@/shared/api";
import { Choice } from "@/shared/ui/choice";
import { Hint } from "@/shared/ui/hint";
import { Section } from "@/shared/ui/section";

import { addSound } from "./add-sound";
import { SoundPicker } from "./sound-picker";
import type { SectionProps } from "./types";

type SoundField = "savedSound" | "markedSound" | "failedSound";

const EVENTS: { field: SoundField; title: string }[] = [
  { field: "savedSound", title: "Клип сохранён" },
  { field: "markedSound", title: "Метка поставлена" },
  { field: "failedSound", title: "Не сохранилось или сломалось" },
];

const VOLUMES = [
  { value: 0, label: "Без звука" },
  { value: 25, label: "Тихо" },
  { value: 50, label: "Обычно" },
  { value: 100, label: "Громко" },
];

/** Настройки, в которых ещё звучит убранный звук, возвращаются к обычному. */
const withoutSound = (settings: Settings, id: string): Partial<Settings> => ({
  ...(settings.savedSound === id && { savedSound: "ding" }),
  ...(settings.markedSound === id && { markedSound: "tick" }),
  ...(settings.failedSound === id && { failedSound: "low" }),
});

export function Sounds({ settings, sounds, onChange, onAct }: SectionProps) {
  const { soundVolume } = settings;
  const [adding, setAdding] = useState(false);

  const pick = (field: SoundField, id: string) => {
    onChange({ [field]: id });
    void commands.playSound(id, soundVolume);
  };
  // Пока один файл расшифровывается, второй не берём: они перепутались бы.
  const add = async (field: SoundField) => {
    setAdding(true);
    await onAct(async () => {
      const id = await addSound();
      if (id) pick(field, id);
    });
    setAdding(false);
  };
  const remove = (id: string) => {
    onChange(withoutSound(settings, id));
    void onAct(() => commands.removeSound(id));
  };

  return (
    <>
      <Section title="Громкость">
        <Choice
          label="Громкость"
          options={VOLUMES}
          value={soundVolume}
          onChange={(volume) => onChange({ soundVolume: volume })}
        />
        <Hint>Сигнал о поломке слышен всегда, даже если остальные выключены.</Hint>
      </Section>
      {EVENTS.map(({ field, title }) => (
        <SoundPicker
          key={field}
          title={title}
          sounds={sounds}
          value={settings[field]}
          onPick={(id) => pick(field, id)}
          adding={adding}
          onAdd={() => void add(field)}
          onRemove={remove}
        />
      ))}
      <Hint>
        Подойдёт mp3, wav, flac, ogg, m4a и почти любой другой звук. Возьму первые 6 секунд и
        выровняю громкость.
      </Hint>
    </>
  );
}
