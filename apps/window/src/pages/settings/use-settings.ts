import { useEffect, useRef, useState } from "react";

import { commands, type Settings, type View } from "@/shared/api";

/** Правка видна сразу, а программа отвечает тем, что легло на диск. Не приняла — вернём прежнее. */
export function useSettings() {
  const [view, setView] = useState<View | null>(null);
  const [fault, setFault] = useState<string | null>(null);
  const latest = useRef(0);

  const refresh = () => void commands.view().then(setView, (reason) => setFault(String(reason)));
  useEffect(refresh, []);

  const attempt = async (action: () => Promise<unknown>) => {
    setFault(null);
    try {
      await action();
    } catch (reason) {
      setFault(String(reason));
      refresh();
    }
  };

  const change = (patch: Partial<Settings>) => {
    if (!view) return;
    const settings = { ...view.settings, ...patch };
    const turn = ++latest.current;
    setView({ ...view, settings });
    void attempt(async () => {
      const saved = await commands.save(settings);
      // Пока сохраняли, могли поменять ещё что-то: старый ответ не нужен.
      if (turn === latest.current) setView((now) => now && { ...now, settings: saved });
    });
  };

  const setAutostart = (autostart: boolean) => {
    setView((now) => now && { ...now, autostart });
    void attempt(() => commands.setAutostart(autostart));
  };

  return { view, fault, change, attempt, setAutostart };
}
