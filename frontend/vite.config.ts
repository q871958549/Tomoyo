import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { viteSingleFile } from 'vite-plugin-singlefile';

const entry = process.env.TOMOYO_ENTRY || 'settings';

export default defineConfig({
  plugins: [svelte({ compilerOptions: { discloseVersion: false } }), viteSingleFile()],
  build: {
    target: 'es2022',
    outDir: 'dist',
    emptyOutDir: false,
    reportCompressedSize: false,
    modulePreload: false,
    assetsInlineLimit: 100_000_000,
    cssCodeSplit: false,
    cssMinify: 'lightningcss',
    minify: 'terser',
    terserOptions: {
      ecma: 2022,
      compress: { passes: 2, toplevel: true, unsafe_arrows: true },
      format: { comments: false },
    },
    rollupOptions: {
      input: `${entry}.html`,
      output: {
        format: 'iife',
      },
    },
  },
});
