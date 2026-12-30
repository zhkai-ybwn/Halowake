import { defineConfig } from 'vitest/config'
import vue from '@vitejs/plugin-vue'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const rootDir = fileURLToPath(new URL('.', import.meta.url))

export default defineConfig({
  plugins: [vue()],
  resolve: {
    alias: {
      '@iconify/vue': '@iconify/vue/offline',
      '@': path.resolve(rootDir, './src'),
    },
  },
  test: {
    environment: 'happy-dom',
    // Let happy-dom provide isolated storage in Node 26 workers without a backing file.
    execArgv: process.versions.node.startsWith('26.') ? ['--no-experimental-webstorage'] : undefined,
    setupFiles: ['./src/test/setup.ts'],
    include: ['src/**/*.test.ts'],
  },
})
