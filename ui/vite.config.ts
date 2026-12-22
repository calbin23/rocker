import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

// `npm run dev` serves the pages itself and passes questions on to `roker serve`.
export default defineConfig({
  plugins: [svelte()],
  build: { target: 'es2023' },
  server: { proxy: { '/api': 'http://127.0.0.1:8118' } },
  test: { include: ['src/**/*.test.ts'] },
});
