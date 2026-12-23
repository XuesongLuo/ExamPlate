import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

export default defineConfig({
  plugins: [vue()],
  worker: { rollupOptions: { output: { inlineDynamicImports:true } } },
  build: { rollupOptions: { input: ['teacher.html', 'student.html'] } }
})
