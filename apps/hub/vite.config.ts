import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

// Em desenvolvimento, /api vai para o arkan-hub. O hub só aceita POST com a origem dele e o
// token da execução, então o proxy reescreve a origem e manda um token combinado:
//   cargo run -p arkan-hub -- --no-open --token dev
//   ARKAN_TOKEN=dev npm run dev
const target = 'http://127.0.0.1:7878'
export default defineConfig({
  plugins: [svelte()],
  server: {
    port: 5173,
    proxy: {
      '/api': {
        target,
        changeOrigin: true,
        headers: { Origin: target, 'X-Arkan-Token': process.env.ARKAN_TOKEN ?? '' },
      },
    },
  },
})
