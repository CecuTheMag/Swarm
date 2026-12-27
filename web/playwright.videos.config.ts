import { defineConfig } from '@playwright/test';
import base from './playwright.config.ts';

// `just videos`: the guide's videos (spec 0050), recorded from the finished site with the
// coordinator, the devices and the models of the browser tests' setup.
const site = new URL(base.use!.baseURL!).port;
process.env.__VITE_ADDITIONAL_SERVER_ALLOWED_HOSTS = 'royak.example';

const args = [
	'--enable-unsafe-webgpu',
	// An address without a port, as people will see it.
	`--host-resolver-rules=MAP royak.example:80 localhost:${site}`,
	'--unsafely-treat-insecure-origin-as-secure=http://royak.example'
];

export default defineConfig({
	...base,
	testDir: 'videos',
	testMatch: '*.video.ts',
	outputDir: 'videos/out',
	preserveOutput: 'always',
	timeout: 900_000,
	expect: { timeout: 60_000 },
	use: {
		baseURL: 'http://royak.example',
		channel: 'chromium',
		viewport: { width: 960, height: 600 },
		deviceScaleFactor: 1.5,
		colorScheme: 'light',
		actionTimeout: 30_000
	},
	projects: (['bg', 'en'] as const).map((lang) => ({
		name: lang,
		grep: new RegExp(` ${lang}$`),
		use: { launchOptions: { args: args } }
	}))
});
