import { defineConfig } from "vite";

// Tauri, geliştirme sırasında LAN üzerindeki bir host'u isteğe bağlı olarak iletir.
// @ts-expect-error Node process tipi yalnızca yapılandırma dosyasında kullanılıyor.
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});
