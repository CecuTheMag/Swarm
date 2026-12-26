// The move to another address (spec 0042), on a copy of the repository's tracked files.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';

const REPO = path.join(import.meta.dirname, '..');
const copy = mkdtempSync(path.join(tmpdir(), 'public-address-'));
after(() => rmSync(copy, { recursive: true, force: true }));

const git = (cwd, ...args) => execFileSync('git', args, { cwd, encoding: 'utf8', maxBuffer: 1 << 26 });
for (const f of git(REPO, 'ls-files', '-z', '--cached', '--others', '--exclude-standard').split('\0')) {
	if (f && !/\.(pdf|bin|png|webp|woff2)$/.test(f)) {
		try {
			cpSync(path.join(REPO, f), path.join(copy, f), { recursive: true });
		} catch (e) {
			if (e.code !== 'ENOENT') throw e;
		}
	}
}
git(copy, 'init', '-q');

const run = (...args) =>
	spawnSync('node', [path.join(REPO, 'scripts/public-address.mjs'), ...args], {
		env: { ...process.env, PUBLIC_ADDRESS_ROOT: copy },
		encoding: 'utf8'
	});
const file = (f) => readFileSync(path.join(copy, f), 'utf8');
const old = run().stdout.trim();

test('the repository agrees with its setting', () => {
	assert.equal(run('check').status, 0, run('check').stderr);
});

test('a move reaches every place, and the old name goes on working', () => {
	const frozen = file('docs/competition/demo-day.md');
	const measured = file('docs/measurements.md');
	const moved = run('set', 'Roiak.Example');
	assert.equal(moved.status, 0, moved.stderr);
	assert.equal(run().stdout.trim(), 'roiak.example');
	assert.equal(run('check').status, 0, run('check').stderr);

	assert.match(file('crates/agent/src/lib.rs'), /"wss:\/\/roiak\.example\/ws\/worker"/);
	assert.match(file('README.md'), /\(https:\/\/roiak\.example\/guide\)/);
	assert.ok(file('deploy/compose.server.yaml').includes(`SWARM_PUBLIC_HOSTS:-roiak.example,${old}}`));
	const caddy = file('deploy/front-proxy.caddy');
	assert.ok(caddy.includes(`\nroiak.example, ${old} {\n`));
	assert.ok(caddy.includes(`host ${old}\n`) && caddy.includes('redir @former https://roiak.example{uri}'));
	// The app's own identity is not an address: with another, it would forget its sign-in.
	assert.match(file('desktop/src-tauri/tauri.conf.json'), /"identifier": "org\.swarmrelay\.desktop"/);
	// The competition's documents only when asked, history never.
	assert.equal(file('docs/competition/demo-day.md'), frozen);
	assert.equal(file('docs/measurements.md'), measured);
	run('set', 'roiak.example', '--competition');
	assert.ok(!file('docs/competition/demo-day.md').includes(old));

	// Back again leaves the repository as it was, but for the names that must still work.
	run('set', old, '--competition');
	assert.equal(run('check').status, 0);
	assert.equal(file('README.md'), readFileSync(path.join(REPO, 'README.md'), 'utf8'));
	assert.equal(file('docs/assets/qr.svg'), readFileSync(path.join(REPO, 'docs/assets/qr.svg'), 'utf8'));
	assert.equal(frozen, file('docs/competition/demo-day.md'));
});

test('a place that says something else, and a name that is none, are refused', () => {
	for (const bad of ['https://roiak.example', 'roiak', 'roiak.example/x', '-a.example', 'a b.example']) {
		assert.notEqual(run('set', bad).status, 0, bad);
	}
	const view = path.join(copy, 'desktop/src/lib/view.ts');
	writeFileSync(view, file('desktop/src/lib/view.ts').replaceAll(old, 'elsewhere.example'));
	const found = run('check');
	assert.equal(found.status, 1);
	assert.match(found.stderr, /desktop\/src\/lib\/view\.ts/);
});
