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
    // Автозапуск могли выключить в Диспетчере задач, пока окно было позади.
    const recheck = () =>
      void commands.autostart().then((autostart) => {
        if (latest.current) show({ ...latest.current, autostart });
      });
    addEventListener("focus", recheck);
    return () => removeEventListener("focus", recheck);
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

  /** Действие, после которого меняется не только файл настроек. */
  const act = (action: () => Promise<unknown>) =>
    attempt(async () => {
      await action();
      const fresh = await commands.view();
      show({ ...fresh, settings: latest.current?.settings ?? fresh.settings });
    });

  return { view, fault, change, attempt, act };
}
