import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { tsconfigPaths: true },
  clearScreen: false,
  // Адрес записан в tauri.conf.json: занятый порт должен ронять запуск, а не менять адрес.
  server: { port: 5184, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  build: { target: "chrome120" },
});
