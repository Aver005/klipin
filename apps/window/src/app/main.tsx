import "@/app/styles/index.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { SettingsPage } from "@/pages/settings";

const root = document.getElementById("root");
if (!root) throw new Error("Нет места для окна");

createRoot(root).render(
  <StrictMode>
    <SettingsPage />
  </StrictMode>,
);
