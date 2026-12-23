import type { Place, Screen, Settings } from "@/shared/api";

export interface SectionProps {
  settings: Settings;
  screens: Screen[];
  autostart: boolean;
  onChange: (patch: Partial<Settings>) => void;
  onAutostart: (on: boolean) => void;
  onOpen: (place: Place) => void;
  onChooseFolder: () => void;
}
