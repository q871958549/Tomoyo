import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { viteSingleFile } from 'vite-plugin-singlefile';

const entry = process.env.TOMOYO_ENTRY || 'settings';

export default defineConfig({
  plugins: [svelte({ compilerOptions: { discloseVersion: false, cssHash: ({ hash, css }) => `s${hash(css).slice(0, 4)}` } }), viteSingleFile()],
  build: {
    target: 'es2022',
    cssTarget: 'chrome122',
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
      compress: {
        passes: 4,
        toplevel: true,
        unsafe_arrows: true,
        unsafe_methods: true,
        unsafe_proto: true,
        pure_getters: true,
        hoist_funs: true,
        booleans_as_integers: true,
      },
      mangle: { toplevel: true },
      format: { comments: false, ecma: 2022, wrap_func_args: false },
    },
    rollupOptions: {
      input: `${entry}.html`,
      output: {
        format: 'iife',
        generatedCode: {
          preset: 'es2015',
          constBindings: true,
          arrowFunctions: true,
          objectShorthand: true,
        },
      },
    },
  },
});
