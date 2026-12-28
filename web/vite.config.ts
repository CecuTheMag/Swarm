import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { defineConfig } from 'vitest/config';
import { searchForWorkspaceRoot, type Connect, type Plugin } from 'vite';
import adapter from '@sveltejs/adapter-node';
import { sveltekit } from '@sveltejs/kit/vite';
import { e2ePorts } from './e2e-ports.ts';
import { english } from './english.ts';
import { wantsEnglish } from './languages.js';

const ports = e2ePorts();
/** `SITE_LANG=en` builds (or serves in development) the site in English (spec 0049). */
const inEnglish = process.env.SITE_LANG === 'en';

/** Where cargo writes the CPU-fallback kernels that `#lib/templates.ts` imports, and the
 * ready experiments of `#lib/experiments/module.ts`. */
const KERNELS_WASM_DIR = '../target/wasm32-unknown-unknown/release';

/** Builds crates/kernels-wasm and crates/experiments before anything imports them, so the
 * site never ships stale modules. */
function kernelsWasm(): Plugin {
	let built = false;
	return {
		name: 'swarm:kernels-wasm',
		buildStart() {
			if (built) return;
			execFileSync(
				'cargo',
				[
					...['build', '-p', 'kernels-wasm', '-p', 'experiments'],
					...['--target', 'wasm32-unknown-unknown', '--release']
				],
				{ cwd: '..', stdio: 'inherit' }
			);
			built = true;
		}
	};
}

/** `pnpm preview` answers in either language, as tls-server.js does on the server. */
function bothLanguages(): Plugin {
	return {
		name: 'swarm:both-languages',
		async configurePreviewServer(server) {
			const built = new URL('./build-en/handler.js', import.meta.url);
			if (!existsSync(built)) return;
			const { handler } = (await import(built.href)) as { handler: Connect.NextHandleFunction };
			server.middlewares.use((req, res, next) =>
				wantsEnglish(req) && !/^\/(?:api|ws)(?:\/|$)/.test(req.url ?? '')
					? handler(req, res, next)
					: next()
			);
		}
	};
}

export default defineConfig(({ command }) => ({
	plugins: [
		...(inEnglish ? [english()] : []),
		bothLanguages(),
		kernelsWasm(),
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true,
				// Older syntax that Svelte 5 still runs as before; it goes with Svelte 6.
				warningFilter: ({ code }) =>
					!['action_deprecated', 'class_directive_deprecated', 'const_tag_deprecated'].includes(
						code
					)
			},
			adapter: adapter({ out: inEnglish ? 'build-en' : 'build' }),
			...(inEnglish && { appDir: '_en', outDir: '.svelte-kit/en' }),
			// The site loads nothing from other origins and no other site may frame it
			// (spec 0016). Inline scripts carry a nonce per response; WebAssembly compiles
			// from the site's own modules; styles may be inline, as Svelte sets style
			// attributes. Older Safari does not count a same-origin WebSocket as 'self',
			// hence wss: for the worker's connection; ws: only in development, as the
			// built site is served over HTTPS or on this machine (spec 0023).
			csp: {
				mode: 'auto',
				directives: {
					'default-src': ['self'],
					'script-src': ['self', 'wasm-unsafe-eval'],
					'style-src': ['self', 'unsafe-inline'],
					'img-src': ['self', 'data:', 'blob:'],
					'font-src': ['self', 'data:'],
					'connect-src': command === 'build' ? ['self', 'wss:'] : ['self', 'ws:', 'wss:'],
					'worker-src': ['self'],
					'object-src': ['none'],
					'base-uri': ['self'],
					'form-action': ['self'],
					'frame-ancestors': ['none']
				}
			}
		})
	],
	worker: { plugins: () => (inEnglish ? [english()] : []) },
	server: {
		host: true,
		port: 7701,
		strictPort: true,
		// `just share` serves the dev server over HTTPS at this machine's
		// Tailscale name, so lab PCs and phones get a secure context.
		allowedHosts: ['.ts.net'],
		fs: { allow: [searchForWorkspaceRoot(process.cwd()), '../templates', KERNELS_WASM_DIR] },
		// Same origin for the page and the coordinator, so WebGPU's secure-context
		// requirement is met by a single TLS endpoint.
		proxy: {
			// The Host header stays the page's, as behind Caddy in production: the coordinator
			// checks that changes come from this site (Origin = Host, spec 0010).
			// By address, not by name: each request would look `localhost` up, and macOS now and
			// then answers one of two simultaneous lookups only after 5 seconds.
			'/api': { target: `http://127.0.0.1:${ports.api}`, changeOrigin: false },
			'/ws': { target: `ws://127.0.0.1:${ports.api}`, ws: true }
		}
	},
	// The model runtime (spec 0017) loads only with the first language-model unit; bundled
	// up front, so the dev server does not reload the page mid-unit to optimise it then.
	optimizeDeps: { include: ['@huggingface/transformers'] },
	preview: {
		port: ports.site,
		strictPort: true
	},
	test: {
		expect: { requireAssertions: true },
		projects: [
			{
				extends: './vite.config.ts',
				test: {
					name: 'server',
					environment: 'node',
					include: ['src/**/*.{test,spec}.{js,ts}'],
					exclude: ['src/**/*.svelte.{test,spec}.{js,ts}']
				}
			}
		]
	}
}));
