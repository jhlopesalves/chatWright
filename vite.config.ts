import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { svelteTesting } from '@testing-library/svelte/vite';

export default defineConfig({
  plugins: [svelte(), svelteTesting()],
  clearScreen: false,
  server: {
    host: '0.0.0.0',
    port: 1420,
    strictPort: true,
    // Tauri watches native sources; Vite must not scan Rust/Android build artefacts.
    watch: { ignored: ['**/src-tauri/**'] },
  },
  build: {
    target: 'es2021',
    rollupOptions: {
      output: {
        // Keep the technical renderers independently cacheable; both are local
        // static imports; final-message enhancements are scheduled separately.
        manualChunks(id) {
          if (id.includes('/node_modules/katex/')) return 'math';
          if (id.includes('/node_modules/highlight.js/')) return 'highlighting';
        },
      },
    },
  },
  test: { environment: 'jsdom', include: ['tests/*.test.ts'] },
});
