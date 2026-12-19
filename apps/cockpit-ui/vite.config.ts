import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  server: {
    port: 5173,
    strictPort: true,
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    chunkSizeWarningLimit: 350,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("node_modules/react") || id.includes("node_modules/react-dom")) {
            return "vendor-react";
          }
          if (id.includes("node_modules/@xterm")) {
            return "vendor-xterm";
          }
          if (id.includes("node_modules/@tauri-apps")) {
            return "vendor-tauri";
          }
          return undefined;
        },
      },
    },
  },
});
