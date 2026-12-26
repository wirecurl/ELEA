import { defineConfig, mergeConfig } from 'vitest/config'

import viteConfig from './vite.config.ts'

export default mergeConfig(
  viteConfig,
  defineConfig({
    test: {
      environment: 'happy-dom',
      include: ['*.test.ts', 'src/**/*.test.{ts,tsx}'],
      setupFiles: ['src/test/setup.ts'],
      testTimeout: 60_000,
      // Vitest empties stylesheets; the tests read the design tokens from the source of this one.
      css: { include: [/index\.css\?raw$/] },
    },
  }),
)
