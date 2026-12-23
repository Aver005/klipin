import { useEffect, useEffectEvent, useState } from "react";

const MODIFIERS = new Set(["Control", "Alt", "Shift", "Meta"]);

/** Ждёт клавишу. Имя берём по месту на клавиатуре, раскладка и NumLock не важны. */
export function useKeyCapture(onKeys: (keys: string) => void) {
  const [waiting, setWaiting] = useState(false);

  const press = useEffectEvent((event: KeyboardEvent) => {
    event.preventDefault();
    if (event.key === "Escape") return setWaiting(false);
    if (MODIFIERS.has(event.key)) return;
    const held = [event.ctrlKey && "Ctrl", event.altKey && "Alt", event.shiftKey && "Shift"];
    setWaiting(false);
    onKeys([...held.filter(Boolean), event.code.replace(/^(?:Key|Digit)/, "")].join("+"));
  });

  useEffect(() => {
    if (!waiting) return;
    const cancel = () => setWaiting(false);
    addEventListener("keydown", press);
    addEventListener("blur", cancel);
    return () => {
      removeEventListener("keydown", press);
      removeEventListener("blur", cancel);
    };
  }, [waiting]);

  return { waiting, start: () => setWaiting(true) };
}

const NAMES: Record<string, string> = {
  Space: "Пробел",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
};

/** `Ctrl+Numpad5` → «Ctrl + Numpad 5» */
export const readableKeys = (keys: string) =>
  keys
    .split("+")
    .map((key) => NAMES[key] ?? key.replace(/^Numpad(?=.)/, "Numpad "))
    .join(" + ");
