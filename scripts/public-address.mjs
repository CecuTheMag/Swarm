#!/usr/bin/env node
// One setting for the public address (spec 0042): deploy/public-address.
//
//   node scripts/public-address.mjs             the address
//   node scripts/public-address.mjs check       every place agrees with the setting (CI)
//   node scripts/public-address.mjs set NAME    moves everything to NAME
//       --competition                           docs/competition too (its sources; the PDFs
//                                               and pictures are built again by hand)
//
// `set` rewrites the installers' and apps' default server, the coordinator's accepted
// names, the Caddy block, the links and the README's QR code. The old name stays in the
// setting as a former one: the server goes on answering on it. Needs `pnpm install` in web/.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';

const ROOT = process.env.PUBLIC_ADDRESS_ROOT ?? path.join(import.meta.dirname, '..');
const SETTING = 'deploy/public-address';
const CADDY = 'deploy/front-proxy.caddy';
const COMPOSE = 'deploy/compose.server.yaml';
const QR = 'docs/assets/qr.svg';
// What was measured or decided then stays as it was written.
const HISTORY = ['docs/measurements.md', 'docs/specs/', 'AI/', 'PLAN.md', 'REVIEW.md'];
const COMPETITION = 'docs/competition/';
// Written by their own rules below: these also hold the former names.
const OWN_RULES = [SETTING, CADDY, COMPOSE, QR];

const at = (file) => path.join(ROOT, file);
const read = (file) => readFileSync(at(file), 'utf8');
const fail = (why) => {
	console.error(why);
	process.exit(1);
};

const setting = read(SETTING);
const names = setting
	.split('\n')
	.map((l) => l.trim())
	.filter((l) => l && !l.startsWith('#'));
const [current, ...former] = names;
const HOST = /^(?=.{4,253}$)([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z][a-z0-9-]*[a-z0-9]$/;
if (!names.every((n) => HOST.test(n))) fail(`${SETTING}: not a host name`);

/** Text files that name the address and are kept up to date. */
function files(competition) {
	const tracked = execFileSync('git', ['ls-files', '-z', '--cached', '--others', '--exclude-standard'], {
		cwd: ROOT,
		encoding: 'utf8',
		maxBuffer: 1 << 26
	}).split('\0');
	return tracked.filter(
		(f) =>
			f &&
			!OWN_RULES.includes(f) &&
			!HISTORY.some((h) => f === h || (h.endsWith('/') && f.startsWith(h))) &&
			(competition || !f.startsWith(COMPETITION)) &&
			!/\.(png|jpe?g|webp|ico|icns|woff2?|pdf|zip|bin|onnx|wasm|mp4|svgz)$/i.test(f)
	);
}

function text(file) {
	try {
		const t = read(file);
		return t.includes('\0') ? '' : t;
	} catch {
		return ''; // Deleted, or a link to nowhere.
	}
}

/** `name` where it stands on its own, not inside a longer one. */
const mention = (name) =>
	new RegExp(`(?<![a-z0-9-]|[a-z0-9]\\.)${name.replaceAll('.', '\\.')}(?![a-z0-9-]|\\.[a-z0-9])`, 'gi');

function compose(all) {
	const line = /(SWARM_PUBLIC_HOSTS: \$\{SWARM_PUBLIC_HOSTS:-)[^}]*(\})/;
	const old = read(COMPOSE);
	if (!line.test(old)) fail(`${COMPOSE}: no SWARM_PUBLIC_HOSTS line`);
	return old.replace(line, `$1${all.join(',')}$2`);
}

const FORMER = ['\t# <former names>', '\t# </former names>'];
function caddy([now, ...before]) {
	const site = /^[a-z0-9.-]+(?:, [a-z0-9.-]+)* \{$/m;
	const old = read(CADDY);
	const [start, end] = FORMER.map((m) => old.indexOf(m));
	if (!site.test(old) || start < 0 || end < start) fail(`${CADDY}: not the block this knows`);
	// Apps and devices stay on the name they know; people are taken to the new one.
	const redirect = before.length
		? `\t@former {\n\t\thost ${before.join(' ')}\n\t\tmethod GET HEAD\n` +
			`\t\tnot path /ws/* /api/* /v1/* /agent/* /runtimes/* /healthz\n\t}\n` +
			`\tredir @former https://${now}{uri} 302\n`
		: '';
	return (old.slice(0, start) + `${FORMER[0]}\n${redirect}` + old.slice(end)).replace(
		site,
		`${[now, ...before].join(', ')} {`
	);
}

function qr(name) {
	const { encode } = createRequire(path.join(import.meta.dirname, '../web/package.json'))('uqr');
	const { data, size } = encode(`https://${name}/worker`, { ecc: 'M', border: 0 });
	const runs = data
		.flatMap((row, y) => row.map((dark, x) => (dark ? `M${x} ${y}h1v1h-1z` : '')))
		.join('');
	return (
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="-3 -3 ${size + 6} ${size + 6}" shape-rendering="crispEdges">` +
		`<rect x="-3" y="-3" width="${size + 6}" height="${size + 6}" fill="#fff"/>` +
		`<path fill="#2b2236" d="${runs}"/></svg>\n`
	);
}

function check() {
	const wrong = [];
	for (const [file, want] of [
		[COMPOSE, compose(names)],
		[CADDY, caddy(names)],
		[QR, qr(current)]
	]) {
		if (read(file) !== want) wrong.push(`${file} is not for ${names.join(', ')}`);
	}
	for (const file of files(false)) {
		const t = text(file);
		for (const name of former) {
			if (mention(name).test(t)) wrong.push(`${file} still names ${name}`);
		}
	}
	// Where a program takes its server from: a name typed by hand there would be missed.
	for (const [file, line] of [
		['crates/agent/src/lib.rs', `pub const PUBLIC_URL: &str = "wss://${current}/ws/worker";`],
		['desktop/src/lib/view.ts', `export const PUBLIC_URL = 'wss://${current}/ws/worker';`],
		['desktop/src/lib/account.svelte.ts', `export const PUBLIC_SERVER = 'https://${current}';`],
		['desktop/src/screens/About.svelte', `const SITE = 'https://${current}';`],
		['desktop/src-tauri/tauri.conf.json', `"homepage": "https://${current}"`]
	]) {
		if (!text(file).includes(line)) wrong.push(`${file} does not have: ${line}`);
	}
	if (wrong.length) fail(`${wrong.join('\n')}\nRun: node scripts/public-address.mjs set ${current}`);
	console.log(`every place says ${current}${former.length ? `, and ${former.join(', ')} still works` : ''}`);
}

function set(name, competition) {
	if (!HOST.test(name)) fail(`${name}: a name like roiak.example, without https:// or a path`);
	const all = [name, ...names.filter((n) => n !== name)];
	for (const file of files(competition)) {
		const old = text(file);
		const now = names
			.filter((n) => n !== name)
			.reduce((t, n) => t.replace(mention(n), name), old);
		if (now !== old) {
			writeFileSync(at(file), now);
			console.log(`  ${file}`);
		}
	}
	const comments = setting.split('\n').filter((l) => l.startsWith('#'));
	const written = [
		[COMPOSE, compose(all)],
		[CADDY, caddy(all)],
		[QR, qr(name)],
		[SETTING, [...comments, ...all, ''].join('\n')]
	];
	for (const [file, now] of written) {
		if (read(file) !== now) {
			writeFileSync(at(file), now);
			console.log(`  ${file}`);
		}
	}
	console.log(`The address is ${name}. What is left to do by hand: docs/public-address.md`);
}

const args = process.argv.slice(2);
const competition = args.includes('--competition');
const [what, name] = args.filter((a) => a !== '--competition');
if (what === undefined) console.log(current);
else if (what === 'check') check();
else if (what === 'set' && name) set(name.toLowerCase(), competition);
else fail('usage: public-address.mjs [check | set NAME [--competition]]');
