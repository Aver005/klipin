/** Собирает запись, окно и установщик. Итог: target/release/bundle/nsis. */

import { mkdir } from "node:fs/promises";

import { $ } from "bun";

const root = `${import.meta.dir}/..`;
const app = `${root}/apps/window`;
const binaries = `${app}/src-tauri/binaries`;

await $`cargo build --release -p klipin-recorder`.cwd(root);

// Tauri ждёт соседнюю программу с названием платформы в имени.
const platform = (await $`rustc --print host-tuple`.text()).trim();
await mkdir(binaries, { recursive: true });
await Bun.write(
  `${binaries}/klipin-${platform}.exe`,
  Bun.file(`${root}/target/release/klipin.exe`),
);

await $`bun run tauri build --config src-tauri/installer/bundle.json`.cwd(app);

if (await Bun.file(`${root}/secrets/nvfbc.key`).exists())
  console.log("В этой сборке лежит ключ NvFBC: она для себя, раздавать её нельзя.");
