import { useEffect, useRef, useState } from "react";

import { commands, type Settings, type View } from "@/shared/api";

/** Правка видна сразу, а программа отвечает тем, что легло на диск. Не приняла — вернём прежнее. */
export function useSettings() {
  const [view, setView] = useState<View | null>(null);
  const [fault, setFault] = useState<string | null>(null);
  // Правки копятся здесь, а не в кадре экрана: две подряд не затрут друг друга.
  const latest = useRef<View | null>(null);
  const queue = useRef(Promise.resolve());

  const show = (next: View) => {
    latest.current = next;
    setView(next);
  };

  const attempt = async (action: () => Promise<unknown>) => {
    setFault(null);
    try {
      await action();
    } catch (reason) {
      setFault(String(reason));
      await commands.view().then(show, () => undefined);
    }
  };

  useEffect(() => {
    void commands.view().then(show, (reason) => setFault(String(reason)));
  }, []);

  const change = (patch: Partial<Settings>) => {
    if (!latest.current) return;
    const settings = { ...latest.current.settings, ...patch };
    show({ ...latest.current, settings });
    queue.current = queue.current.then(() =>
      attempt(async () => {
        const saved = await commands.save(settings);
        // Пока сохраняли, могли поменять ещё что-то: старый ответ не нужен.
        if (latest.current?.settings === settings) show({ ...latest.current, settings: saved });
      }),
    );
  };

  const setAutostart = (autostart: boolean) => {
    if (latest.current) show({ ...latest.current, autostart });
    void attempt(() => commands.setAutostart(autostart));
  };

  return { view, fault, change, attempt, setAutostart };
}
