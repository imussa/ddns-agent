import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Tauri 会以 devUrl 访问这个端口，必须固定，不能让它自动漂移
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 5183,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    target: "chrome110",
    sourcemap: false,
  },
});
