import { useEffect, useRef, useState } from "react";

import { commands, type Settings, type View } from "@/shared/api";

/** Правка видна сразу. Не принялась — пропадает только она, соседние остаются. */
export function useSettings() {
  const [view, setView] = useState<View | null>(null);
  const [fault, setFault] = useState<string | null>(null);
  /** То, что точно лежит на диске. */
  const known = useRef<View | null>(null);
  /** Правки, которые ещё едут на диск, по порядку. */
  const pending = useRef<Partial<Settings>[]>([]);
  const queue = useRef(Promise.resolve());

  const show = (next = known.current) => {
    known.current = next;
    setView(next && { ...next, settings: Object.assign({}, next.settings, ...pending.current) });
  };

  const attempt = async (action: () => Promise<unknown>) => {
    setFault(null);
    try {
      await action();
    } catch (reason) {
      setFault(String(reason));
    }
  };

  useEffect(() => {
    void commands.view().then(show, (reason) => setFault(String(reason)));
    // Автозапуск могли выключить в Диспетчере задач, пока окно было позади.
    const recheck = () =>
      void commands.autostart().then((autostart) => {
        if (known.current) show({ ...known.current, autostart });
      });
    addEventListener("focus", recheck);
    return () => removeEventListener("focus", recheck);
  }, []);

  const save = async (patch: Partial<Settings>) => {
    if (!known.current) return;
    const settings = await commands.save({ ...known.current.settings, ...patch });
    known.current = { ...known.current, settings };
  };

  const change = (patch: Partial<Settings>) => {
    pending.current.push(patch);
    show();
    queue.current = queue.current.then(async () => {
      await attempt(() => save(patch));
      pending.current = pending.current.filter((other) => other !== patch);
      show();
    });
  };

  /** Действие, после которого меняется не только файл настроек. */
  const act = async (action: () => Promise<unknown>) => {
    await attempt(action);
    await queue.current;
    await commands.view().then(show, () => undefined);
  };

  return { view, fault, change, attempt, act };
}
