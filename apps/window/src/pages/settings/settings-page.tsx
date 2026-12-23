import { useState } from "react";

import { commands } from "@/shared/api";

import { TABS, type TabName } from "./sections";
import { SideBar } from "./side-bar";
import { StatusCard } from "./status-card";
import { useSettings } from "./use-settings";
import { useStatus } from "./use-status";

export function SettingsPage() {
  const [tab, setTab] = useState<TabName>("clips");
  const { view, fault, change, attempt, setAutostart } = useSettings();
  const status = useStatus();
  const { title, body: Body } = TABS[tab];

  const chooseFolder = () =>
    attempt(async () => {
      const folder = await commands.chooseFolder();
      if (folder) change({ folder });
    });

  return (
    <div className="flex h-full">
      <SideBar current={tab} onPick={setTab}>
        <StatusCard status={status} onTurnOn={() => void attempt(commands.turnOn)} />
      </SideBar>
      <main key={tab} className="flex-1 overflow-y-auto [scrollbar-gutter:stable]">
        <div className="mx-auto max-w-2xl space-y-8 px-8 py-7">
          <h1 className="text-xl font-semibold tracking-tight">{title}</h1>
          {fault && (
            <p role="alert" className="text-sm text-trouble">
              Не получилось: {fault}
            </p>
          )}
          {view && (
            <Body
              {...view}
              onChange={change}
              onAutostart={setAutostart}
              onOpen={(place) => void attempt(() => commands.openPlace(place))}
              onChooseFolder={() => void chooseFolder()}
            />
          )}
        </div>
      </main>
    </div>
  );
}
