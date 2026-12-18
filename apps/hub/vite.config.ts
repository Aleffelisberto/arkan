import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

// Em desenvolvimento, /api vai para o arkan-hub (cargo run -p arkan-hub -- --no-open).
export default defineConfig({
  plugins: [svelte()],
  server: { port: 5173, proxy: { '/api': 'http://127.0.0.1:7878' } },
})
