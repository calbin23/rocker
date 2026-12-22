import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

// `npm run dev` serves the pages itself and passes questions on to `roker serve`, which shows the built
// pages at /gto/: they find their files next to them.
export default defineConfig({
  base: './',
  plugins: [svelte()],
  build: { target: 'es2023' },
  server: { port: 5174, proxy: { '/api': 'http://127.0.0.1:8118' } },
  test: { include: ['src/**/*.test.ts'] },
});
