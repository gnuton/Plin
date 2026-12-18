import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { svelteTesting } from '@testing-library/svelte/vite';


// Vite serializes void elements with a trailing slash. Keep the daemon's
// exact placeholder tag form (no slash) in the built index so plind can
// validate and inject it deterministically.
const plinSessionPlaceholder = () => ({
  name: 'plin-session-placeholder',
  enforce: 'post' as const,
  transformIndexHtml: {
    order: 'post' as const,
    handler(html: string) {
      return html.replace(
        '<meta name="plin-session" content="__PLIN_TOKEN__" />',
        '<meta name="plin-session" content="__PLIN_TOKEN__">',
      );
    },
  },
});

export default defineConfig({
  plugins: [svelte(), svelteTesting({ autoCleanup: false }), plinSessionPlaceholder()],
  base: '/',
  build: {
    target: 'es2022',
    sourcemap: false,
    assetsDir: 'assets',
    emptyOutDir: true,
  },
  server: {
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
  },
  test: {
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    include: ['src/**/*.{test,spec}.ts'],
  },
});
