import { Clapperboard, Keyboard, MapPin, Settings2, Video, type LucideIcon } from "lucide-react";
import type { ComponentType } from "react";

import { Clips } from "./clips";
import { Keys } from "./keys";
import { Marks } from "./marks";
import { Program } from "./program";
import { Recording } from "./recording";
import type { SectionProps } from "./types";

interface Tab {
  title: string;
  icon: LucideIcon;
  body: ComponentType<SectionProps>;
}

export const TABS = {
  clips: { title: "Клипы", icon: Clapperboard, body: Clips },
  keys: { title: "Клавиши и сигналы", icon: Keyboard, body: Keys },
  marks: { title: "Метки и черновики", icon: MapPin, body: Marks },
  recording: { title: "Запись", icon: Video, body: Recording },
  program: { title: "Программа", icon: Settings2, body: Program },
} satisfies Record<string, Tab>;

export type TabName = keyof typeof TABS;
export const TAB_NAMES = Object.keys(TABS) as TabName[];
