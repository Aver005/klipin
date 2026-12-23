import type { ReactNode } from "react";

import { TABS, TAB_NAMES, type TabName } from "./sections";

interface SideBarProps {
  current: TabName;
  onPick: (tab: TabName) => void;
  children: ReactNode;
}

export function SideBar({ current, onPick, children }: SideBarProps) {
  return (
    <aside className="flex w-60 shrink-0 flex-col justify-between bg-side p-3">
      <nav className="space-y-0.5">
        {TAB_NAMES.map((name) => {
          const { title, icon: Icon } = TABS[name];
          return (
            <button
              key={name}
              type="button"
              aria-current={name === current ? "page" : undefined}
              onClick={() => onPick(name)}
              className="flex h-9 w-full items-center gap-2.5 rounded-lg px-3 text-left text-sm text-dim transition-colors hover:text-ink aria-[current=page]:bg-ink/8 aria-[current=page]:font-medium aria-[current=page]:text-ink"
            >
              <Icon className="size-4 shrink-0" />
              {title}
            </button>
          );
        })}
      </nav>
      <div className="px-3 pb-2">{children}</div>
    </aside>
  );
}
