import { useEffect, useRef, useState } from "react";

import { commands, type Settings } from "@/shared/api";

export const USUAL_TEMPLATE = "{игра} {дата} - {время}";

/** Живой пример имени и вставка кусочков туда, где стоит курсор. */
export function useClipName(settings: Settings) {
  const { folder, splitByGame } = settings;
  const [draft, setDraft] = useState<string | null>(null);
  const [example, setExample] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const nameTemplate = draft ?? settings.nameTemplate;

  useEffect(() => {
    let fresh = true;
    void commands.example({ ...settings, nameTemplate }).then((path) => {
      if (fresh) setExample(path);
    });
    return () => {
      fresh = false;
    };
    // Остальные настройки на имя не влияют.
  }, [nameTemplate, folder, splitByGame]);

  // Правим само поле, как это сделал бы человек: сохранится, когда он из него выйдет.
  const insert = (piece: string) => {
    const field = input.current;
    if (!field) return;
    field.focus();
    field.setRangeText(
      piece,
      field.selectionStart ?? field.value.length,
      field.selectionEnd ?? field.value.length,
      "end",
    );
    field.dispatchEvent(new Event("input", { bubbles: true }));
  };

  return { input, example, setDraft, insert };
}
