import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import path from 'path'
import { execFileSync } from 'node:child_process'

// https://vite.dev/config/
export default defineConfig({
  publicDir: false,
  server: {
    watch: {
      // Cargo 在 Windows 链接期间会独占调试文件，Vite 监听它们会触发 EBUSY。
      ignored: ['**/src-tauri/target/**'],
    },
  },
  plugins: [
    vue(),
    {
      name: 'third-party-notices',
      apply: 'build',
      generateBundle(_options, bundle) {
        const retained = Object.values(bundle).flatMap(chunk =>
          chunk.type === 'chunk'
            ? Object.entries(chunk.modules).filter(([, module]) => module.renderedLength > 0).map(([id]) => id)
            : [],
        )
        const { text, manifest } = JSON.parse(execFileSync(process.execPath, ['scripts/third-party-notices.mjs'], {
          input: JSON.stringify(retained),
          maxBuffer: 16 * 1024 * 1024,
          encoding: 'utf8',
        }))
        this.emitFile({ type: 'asset', fileName: 'third-party-manifest.json', source: JSON.stringify({ ...manifest, noticesText: text }) })
      },
    },
  ],
  resolve: {
    alias: {
      '@iconify/vue': '@iconify/vue/offline',
      // 配置 `@` 指向 src 目录
      '@': path.resolve(__dirname, './src')
    }
  }
})
