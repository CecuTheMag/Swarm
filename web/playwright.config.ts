import { defineConfig } from '@playwright/test';
import { e2ePorts } from './e2e-ports.ts';

// The browser tests drive the real system: coordinator + built site + WebGPU.
// They use their own database so dev data never interferes. Two runs at once
// (`just e2e-halves`) each have their own coordinator, site and database (e2e-ports.ts).
const { slot, api, site } = e2ePorts();
const DATABASE_URL =
	process.env.E2E_DATABASE_URL ??
	`postgres://swarm:swarm@127.0.0.1:7732/swarm_e2e${slot ? `_${slot}` : ''}`;

export default defineConfig({
	testDir: 'e2e',
	testMatch: '**/*.e2e.ts',
	outputDir: slot ? `test-results-${slot}` : 'test-results',
	timeout: 60_000,
	// CI's machines, WebKit's above all, go seconds without running a page's scripts.
	expect: { timeout: process.env.CI ? 20_000 : 5_000 },
	// One coordinator serves every test, and the worker test counts connected workers.
	workers: 1,
	// A failure on CI keeps its trace (CI uploads test-results).
	use: {
		baseURL: `http://localhost:${site}`,
		trace: 'retain-on-failure',
		// The console's full view (spec 0043): the tests use every section. What a new
		// person sees is e2e/start.e2e.ts.
		storageState: {
			cookies: [],
			origins: [
				{
					origin: `http://localhost:${site}`,
					localStorage: [{ name: 'swarm.console.full', value: '1' }]
				}
			]
		}
	},
	projects: [
		{
			name: 'webgpu',
			use: {
				launchOptions: {
					// Headless Chromium exposes WebGPU (software adapter) only with these flags.
					args: ['--enable-unsafe-webgpu', '--enable-features=Vulkan']
				}
			}
		},
		// Without the flags there is no WebGPU, so workers fall back to the CPU.
		{ name: 'cpu' },
		{ name: 'firefox', use: { browserName: 'firefox' } },
		// Safari's engine. Needs system libraries Playwright supports on Ubuntu only:
		// `just e2e-webkit` runs it in Playwright's container.
		{ name: 'webkit', use: { browserName: 'webkit' } }
	],
	webServer: [
		{
			// The catalog's tiny test model must be on disk before the coordinator serves it
			// (spec 0017); the script skips files already there with the right hash, so this
			// costs nothing after the first run and a fresh checkout needs no extra step.
			command: 'python3 scripts/models.py --test && cargo run -p coordinator',
			cwd: '..',
			url: `http://127.0.0.1:${api}/healthz`,
			// One browser worker per test: it cannot verify itself (spec 0004).
			env: {
				DATABASE_URL,
				COORDINATOR_ADDR: `127.0.0.1:${api}`,
				RUST_LOG: 'warn',
				SWARM_REDUNDANCY: '1',
				// As on the public server; the same password as e2e/submit.ts.
				SWARM_SUBMIT_TOKEN: 'e2e-submit-password',
				// The platform admin the console tests sign in as (e2e/submit.ts).
				SWARM_BOOTSTRAP_ADMIN: 'e2e-admin@swarm.test:e2e admin password',
				// It signs in with a password alone; what that would forbid it is tested in
				// crates/coordinator/tests/accounts.rs and e2e/second-step.e2e.ts.
				SWARM_ADMIN_SECOND_STEP: 'off',
				// Private data sealed, as on a server (spec 0054). The databases outlive a run: one key.
				SWARM_DATA_KEY: Buffer.from('0123456789abcdef'.repeat(2)).toString('base64'),
				// The catalog's tiny test model (spec 0017), fetched by the command above.
				SWARM_TEST_MODELS: '1'
			},
			reuseExistingServer: false,
			timeout: 300_000
		},
		{
			// Runs beside each other serve the same finished build, which Vite's lock forbids.
			command: process.env.E2E_BUILT ? 'pnpm preview --bypass-lock' : 'pnpm build && pnpm preview',
			url: `http://localhost:${site}`,
			reuseExistingServer: false,
			timeout: 300_000
		}
	]
});
