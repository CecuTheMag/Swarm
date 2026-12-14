import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

// The site's design system (tokens, components, the mark, the icons) is shared from
// web/: the app looks like Рояк because it is built from the same pieces.
const web = fileURLToPath(new URL('../web/src', import.meta.url));

export default defineConfig({
	plugins: [svelte()],
	resolve: { alias: { $web: web } },
	clearScreen: false,
	server: { port: 7702, strictPort: true, fs: { allow: ['..'] } },
	build: { target: 'safari16', outDir: 'dist', emptyOutDir: true },
	test: { include: ['src/**/*.spec.ts'] }
});
