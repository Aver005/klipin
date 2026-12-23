import { commands, type Autostart } from "@/shared/api";
import { Switch } from "@/shared/ui/switch";

import type { SectionProps } from "./types";

type AutostartSwitchProps = Pick<SectionProps, "autostart" | "onAct">;

const HINTS: Record<Autostart["state"], string> = {
  on: "Проверено: Windows запустит Клипин при входе.",
  off: "После перезагрузки ничего не запишется, пока не откроешь Клипин сам.",
  blocked:
    "Windows запретила автозапуск, обычно это делают в Диспетчере задач. Включи тумблер, запрет сниму.",
  lost: "Windows ищет Клипин в старой папке. Включи тумблер, путь исправлю.",
};

const history = ({ state, last }: Autostart) => {
  if (state !== "on") return null;
  return last
    ? `Последний раз запустился сам ${last}.`
    : "Сам ещё не запускался, это проверится при следующем входе.";
};

export function AutostartSwitch({ autostart, onAct }: AutostartSwitchProps) {
  const broken = autostart.state === "blocked" || autostart.state === "lost";

  return (
    <Switch
      label="Запускать вместе с Windows"
      hint={
        <>
          <span className={broken ? "text-amber" : undefined}>{HINTS[autostart.state]}</span>{" "}
          {history(autostart)}
        </>
      }
      checked={autostart.state === "on"}
      onChange={(on) => onAct(() => commands.setAutostart(on))}
    />
  );
}
