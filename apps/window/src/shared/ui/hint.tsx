import type { ReactNode } from "react";

interface HintProps {
  children: ReactNode;
}

export function Hint({ children }: HintProps) {
  return <p className="max-w-[60ch] text-sm leading-relaxed text-dim">{children}</p>;
}
