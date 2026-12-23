import type { ReactNode } from "react";

interface TextButtonProps {
  onClick: () => void;
  children: ReactNode;
}

export function TextButton({ onClick, children }: TextButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="text-sm font-medium text-amber underline-offset-4 hover:underline"
    >
      {children}
    </button>
  );
}
