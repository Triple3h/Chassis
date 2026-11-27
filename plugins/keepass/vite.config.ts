import vue from '@vitejs/plugin-vue'
import tailwindcss from '@tailwindcss/vite'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'
import { manifestPlugin } from '../../scripts/lib/manifest-plugin.mjs'
import { devFsAllow, pluginAliases } from '../../scripts/lib/vite-plugin-vue.mjs'

const root = path.dirname(fileURLToPath(import.meta.url))

export default defineConfig({
  root,
  base: './',
  plugins: [vue(), tailwindcss(), manifestPlugin({ root })],
  resolve: {
    alias: {
      ...pluginAliases(root),
      // kdbxweb 的 UMD 包装在模块初始化时 require('crypto')（Node 实现）。
      // 浏览器里只用 WebCrypto，这里把 node 内置模块指到本地空实现。
      crypto: path.resolve(root, 'src/shims/crypto.ts'),
    },
  },
  server: {
    fs: { allow: devFsAllow(root) },
  },
  build: {
    outDir: path.resolve(root, 'dist'),
    emptyOutDir: true,
    target: 'es2022',
    chunkSizeWarningLimit: 2048,
  },
})
