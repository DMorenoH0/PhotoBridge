import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

// Frontend unit tests only. They cover pure UI logic (device ordering and the
// single-click / double-click interaction in the virtualized grid) and do not
// touch the Tauri IPC layer.
export default defineConfig({
  plugins: [react()],
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
