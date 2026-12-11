import { defineConfig } from "vitest/config";
import path from "node:path";

export default defineConfig({
  resolve: { alias: { "@": path.resolve(import.meta.dirname, "src") } },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    // Windows CI runners can stall for several seconds (seen: 7 s on a test
    // that takes 1 ms elsewhere); the default 5 s turns that into failures.
    testTimeout: 30_000,
    hookTimeout: 30_000,
  },
});
