import {
  AudioLines,
  Clapperboard,
  Keyboard,
  MapPin,
  Settings2,
  Video,
  type LucideIcon,
} from "lucide-react";
import type { ComponentType } from "react";

import { Clips } from "./clips";
import { Keys } from "./keys";
import { Main } from "./main";
import { Marks } from "./marks";
import { Recording } from "./recording";
import { Sounds } from "./sounds";
import type { SectionProps } from "./types";

interface Tab {
  title: string;
  icon: LucideIcon;
  body: ComponentType<SectionProps>;
}

export const TABS = {
  main: { title: "Главное", icon: Settings2, body: Main },
  clips: { title: "Клипы", icon: Clapperboard, body: Clips },
  keys: { title: "Клавиши", icon: Keyboard, body: Keys },
  sounds: { title: "Звуки", icon: AudioLines, body: Sounds },
  marks: { title: "Метки и черновики", icon: MapPin, body: Marks },
  recording: { title: "Запись", icon: Video, body: Recording },
} satisfies Record<string, Tab>;

export type TabName = keyof typeof TABS;
export const TAB_NAMES = Object.keys(TABS) as TabName[];
