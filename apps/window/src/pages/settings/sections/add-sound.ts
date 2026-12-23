import { commands } from "@/shared/api";
import { decodeSound } from "@/shared/lib/decode-sound";

/** Просит файл и возвращает имя звука для настроек. `null` — передумал. */
export async function addSound() {
  const added = await commands.addSound();
  if (added.kind === "done") return added.id;
  if (added.kind === "cancelled") return null;
  return commands.storeSound(await decodeSound(await commands.foreignSound()));
}
