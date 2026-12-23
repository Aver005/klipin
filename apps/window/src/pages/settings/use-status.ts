import { useEffect, useState } from "react";

import { commands, type Status } from "@/shared/api";

const EVERY_MS = 1000;

/** Состояние записи раз в секунду. `undefined` — ещё не спрашивали. */
export function useStatus() {
  const [status, setStatus] = useState<Status | null>();

  useEffect(() => {
    const ask = () => void commands.status().then(setStatus);
    ask();
    const timer = setInterval(ask, EVERY_MS);
    return () => clearInterval(timer);
  }, []);

  return status;
}
