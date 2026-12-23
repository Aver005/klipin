import type { Settings, View } from "@/shared/api";

export interface SectionProps extends View {
  onChange: (patch: Partial<Settings>) => void;
  /** Делает дело, перечитывает состояние и показывает ошибку, если не вышло. */
  onAct: (action: () => Promise<unknown>) => Promise<void>;
  onChooseFolder: () => void;
}
