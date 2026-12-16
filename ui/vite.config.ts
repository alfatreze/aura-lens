import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [
    svelte(),
    {
      name: 'lens-dev-branding',
      apply: (_config, env) => env.mode === 'lens-dev',
      transformIndexHtml: html => html
        .replace('/app-icon.png', '/app-icon-dev.png')
        .replace('<title>Aura Lens</title>', '<title>Aura Lens DEV</title>'),
    },
  ],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
  },
});
