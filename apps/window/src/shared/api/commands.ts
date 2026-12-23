import { invoke } from "@tauri-apps/api/core";

/** Файл настроек целиком. Имена и смысл полей заданы в crates/recorder/src/settings.rs. */
export interface Settings {
  folder: string;
  splitByGame: boolean;
  nameTemplate: string;
  clipSeconds: number;
  longestClipSeconds: number;
  leadSeconds: number;
  memorySeconds: number;
  maxMemoryMb: number;
  soundVolume: number;
  savedSound: string;
  markedSound: string;
  failedSound: string;
  notices: boolean;
  noticesRight: boolean;
  continueLast: boolean;
  saveKey: string;
  markKey: string;
  forgetMinutes: number;
  draftDays: number;
  cs2Kills: boolean;
  /** 0 — нет, 1 — реже, 2 — обычно, 3 — чаще. */
  loudMarks: number;
  draftKills: number;
  gameFps: number;
  desktopFps: number;
  quality: number;
  /** Номер монитора. `null` — главный. */
  screen: number | null;
  driverCapture: boolean;
  voiceApp: string;
  games: string[];
  notGames: string[];
}

export interface Screen {
  width: number;
  height: number;
  primary: boolean;
}

export interface Autostart {
  /** `blocked` — запретила Windows, `lost` — записан путь, где программы нет. */
  state: "on" | "off" | "blocked" | "lost";
  /** Когда Windows запускала Клипин сама. */
  last: string | null;
}

export interface Sound {
  id: string;
  title: string;
  own: boolean;
}

export interface View {
  settings: Settings;
  autostart: Autostart;
  screens: Screen[];
  sounds: Sound[];
}

export interface Status {
  width: number;
  height: number;
  fps: number;
  source: string;
  game: string | null;
  heldSeconds: number;
  memoryMb: number;
  marked: boolean;
  trouble: string | null;
}

/** `foreign` — Windows такой файл не понимает, пробуем расшифровать в окне. */
export type AddedSound = { kind: "cancelled" } | { kind: "done"; id: string } | { kind: "foreign" };

export type Place = "clips" | "drafts" | "log";

export const commands = {
  view: () => invoke<View>("view"),
  save: (settings: Settings) => invoke<Settings>("save", { settings }),
  /** `null` — запись не идёт. */
  status: () => invoke<Status | null>("status"),
  example: (settings: Settings) => invoke<string>("example", { settings }),
  chooseFolder: () => invoke<string | null>("choose_folder"),
  autostart: () => invoke<Autostart>("autostart"),
  addSound: () => invoke<AddedSound>("add_sound"),
  foreignSound: () => invoke<ArrayBuffer>("foreign_sound"),
  storeSound: (samples: Int16Array<ArrayBuffer>) =>
    invoke<string>("store_sound", new Uint8Array(samples.buffer)),
  removeSound: (id: string) => invoke<void>("remove_sound", { id }),
  playSound: (id: string, volume: number) => invoke<void>("play_sound", { id, volume }),
  showNotice: (right: boolean) => invoke<void>("show_notice", { right }),
  openPlace: (place: Place) => invoke<void>("open_place", { place }),
  setAutostart: (on: boolean) => invoke<void>("set_autostart", { on }),
  turnOn: () => invoke<void>("turn_on"),
};
