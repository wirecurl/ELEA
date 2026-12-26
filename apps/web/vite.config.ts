import { fileURLToPath, URL } from 'node:url'

import { paraglideVitePlugin } from '@inlang/paraglide-js'
import tailwindcss from '@tailwindcss/vite'
import { tanstackRouter } from '@tanstack/router-plugin/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

import { gzipBuild } from './gzip-files.ts'

export default defineConfig({
  plugins: [
    // Must come before the React plugin.
    tanstackRouter({ target: 'react', autoCodeSplitting: true, routeFileIgnorePattern: '\\.test\\.tsx?$' }),
    react(),
    tailwindcss(),
    paraglideVitePlugin({
      project: './project.inlang',
      outdir: './src/paraglide',
      // Saved choice, then browser language, then English.
      strategy: ['localStorage', 'preferredLanguage', 'baseLocale'],
    }),
    gzipBuild(),
  ],
  build: {
    rolldownOptions: {
      output: {
        // The libraries every page needs, in chunks of their own: the first paint loads about the same bytes in parallel,
        // and they stay cached when only the app changes. Libraries that only some pages use stay with those pages.
        codeSplitting: {
          groups: [
            { name: 'react', test: /node_modules[\\/](react|react-dom|scheduler)[\\/]/ },
            {
              name: 'tanstack',
              test: /node_modules[\\/]@tanstack[\\/](history|query-core|react-query|react-router|router-core|store|react-store)[\\/]/,
            },
          ],
        },
      },
    },
  },
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  server: {
    // Ports of its own, so it runs beside other apps that take Vite's and the API's usual ones.
    port: 5470,
    strictPort: true,
    proxy: { '/api': process.env.API_URL ?? 'http://127.0.0.1:8470' },
  },
})
