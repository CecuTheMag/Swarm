// The language-model runner hands transformers.js the WebAssembly runtime from our own
// `onnxruntime-web` (runner.ts imports its .wasm and .mjs), so the two must be the very
// same version: with another one every model unit fails on the device. Dependabot does
// not bump it alone (.github/dependabot.yml); this test catches a hand-made mismatch.
import { existsSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { describe, expect, it } from 'vitest';

const require = createRequire(import.meta.url);
const json = (path: string) => JSON.parse(readFileSync(path, 'utf8'));

/** The package.json of an installed package, found from its entry point (some do not
 * export it). */
function manifest(name: string) {
	let dir = dirname(require.resolve(name));
	for (;;) {
		const path = join(dir, 'package.json');
		if (existsSync(path) && json(path).name === name) return json(path);
		const up = dirname(dir);
		if (up === dir) throw new Error(`no package.json for ${name}`);
		dir = up;
	}
}

describe('the language-model runtime', () => {
	it('is the version transformers.js was built for', () => {
		const ours = json(new URL('../../../package.json', import.meta.url).pathname);
		const transformers = manifest('@huggingface/transformers');
		const installed = manifest('onnxruntime-web');
		const wanted = transformers.dependencies['onnxruntime-web'];
		expect(ours.dependencies['onnxruntime-web']).toBe(wanted);
		expect(installed.version).toBe(wanted);
	});
});
