// The desktop app in the soak test (specs 0026, 0031, 0032): over and over, its own sign-in and
// streamed chat (the live test of desktop/src-tauri, built before), and its own coding agent
// (desktop/src/lib/coder.ts), which must repair a small project so that the project's tests pass.
// The commands the model asks for run without a network and see only the project (bubblewrap).
//
//   SWARM_TEST_EMAIL=.. SWARM_TEST_PASSWORD=.. \
//     node scripts/soak-app.mjs COORDINATOR_URL SCHOOL_JSON APP_TEST_BINARY OUT_CSV HOURS [PAUSE_S]
import { spawnSync } from 'node:child_process';
import { appendFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve, sep } from 'node:path';
import { turn } from '../desktop/src/lib/coder.ts';

const [url, school, app, out, hours, pause = '600'] = process.argv.slice(2);
const { key } = JSON.parse(readFileSync(school, 'utf8'));
const call = async (path, body) => {
	const res = await fetch(url + path, {
		method: body ? 'POST' : 'GET',
		headers: { authorization: `Bearer ${key}`, 'content-type': 'application/json' },
		body: body && JSON.stringify(body),
		signal: AbortSignal.timeout(20 * 60_000)
	});
	if (!res.ok) throw new Error(`${path}: ${res.status} ${(await res.text()).slice(0, 200)}`);
	return res.json();
};

const FILES = {
	'prices.py':
		'def total(prices, discount):\n    """The sum of the prices less `discount` percent, rounded to cents."""\n    return round(sum(prices) * discount / 100, 2)\n',
	'test_prices.py':
		'from prices import total\n\nassert total([10, 20], 0) == 30\nassert total([10, 20], 50) == 15\nassert total([19.99], 10) == 17.99\nassert total([], 25) == 0\nprint("all tests pass")\n'
};

function run(project, command, seconds) {
	const r = spawnSync(
		'bwrap',
		['--ro-bind', '/usr', '/usr', '--symlink', 'usr/bin', '/bin', '--symlink', 'usr/lib', '/lib', '--symlink', 'usr/lib', '/lib64',
			'--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp', '--bind', project, '/project', '--chdir', '/project',
			'--unshare-all', '--die-with-parent', '--clearenv', '--setenv', 'PATH', '/usr/bin', 'sh', '-c', command],
		{ encoding: 'utf8', timeout: Math.min(seconds, 60) * 1000, killSignal: 'SIGKILL' }
	);
	if (r.error && r.error.code !== 'ETIMEDOUT') throw r.error;
	return { code: r.status, timed_out: !!r.error, output: `${r.stdout}${r.stderr}`.slice(0, 20_000) };
}

/** The app's tools (workspace.rs) as far as this project needs them. */
function tools(project) {
	const at = (path = '') => {
		const full = resolve(project, path);
		if (full !== project && !full.startsWith(project + sep)) throw new Error('outside the project');
		return full;
	};
	const save = (path, text) => {
		let before = null;
		try {
			before = readFileSync(at(path), 'utf8');
		} catch {}
		mkdirSync(dirname(at(path)), { recursive: true });
		writeFileSync(at(path), text);
		return { before: { path, text: before } };
	};
	return async (name, a) => {
		switch (name) {
			case 'list_files':
				return { files: readdirSync(at(a.path)) };
			case 'read_file':
				return { text: readFileSync(at(a.path), 'utf8').split('\n').map((l, i) => `${i + 1}\t${l}`).join('\n') };
			case 'search':
				return {
					text: readdirSync(project)
						.flatMap((f) => readFileSync(at(f), 'utf8').split('\n').map((l, i) => `${f}:${i + 1}: ${l}`))
						.filter((l) => l.toLowerCase().includes(a.query.toLowerCase()))
						.join('\n')
				};
			case 'write_file':
				return save(a.path, a.content);
			case 'edit_file': {
				const parts = readFileSync(at(a.path), 'utf8').split(a.old_text);
				if (parts.length !== 2) throw new Error(`old_text appears ${parts.length - 1} times`);
				return save(a.path, parts.join(a.new_text));
			}
			case 'run_command':
				return run(project, a.command, a.timeout_seconds ?? 120);
		}
		throw new Error(`no tool ${name}`);
	};
}

async function coder() {
	const project = mkdtempSync(join(tmpdir(), 'soak-app-'));
	try {
		for (const [name, text] of Object.entries(FILES)) writeFileSync(join(project, name), text);
		const conv = {
			project,
			mode: 'auto',
			model: (await call('/v1/models')).data[0].id,
			messages: [{ role: 'user', content: 'Тестовете (python3 test_prices.py) не минават. Поправи prices.py, без да променяш тестовете.' }],
			turns: {},
			calls: {},
			changes: []
		};
		const ended = await turn(
			conv,
			{
				chat: (body) => call('/v1/chat/completions', body),
				tool: tools(project),
				approve: async () => true,
				changed() {},
				stopped: () => false
			},
			'Linux'
		);
		const steps = Object.values(conv.calls).length;
		writeFileSync(join(project, 'test_prices.py'), FILES['test_prices.py']);
		const r = run(project, 'python3 test_prices.py', 20);
		if (ended !== 'done' || r.code !== 0) throw new Error(`${ended} after ${steps} tool calls: ${r.output.slice(-200)}`);
		return `${steps} tool calls`;
	} finally {
		rmSync(project, { recursive: true });
	}
}

async function account() {
	const network = (await call('/api/key')).id;
	const r = spawnSync(app, ['--ignored', '--exact', 'account::tests::signs_in_and_chats_through_a_coordinator'], {
		encoding: 'utf8',
		timeout: 15 * 60_000,
		env: { ...process.env, SWARM_TEST_SERVER: url, SWARM_TEST_NETWORK: network }
	});
	if (r.status !== 0 || !r.stdout.includes('1 passed')) throw new Error(`${r.stdout}${r.stderr}`.slice(-300));
	return '';
}

writeFileSync(out, 'time,work,seconds,ok,detail\n');
const end = Date.now() + Number(hours) * 3_600_000;
const tally = { account: [0, 0], coder: [0, 0] };
do {
	for (const [name, work] of Object.entries({ account, coder })) {
		const start = Date.now();
		let ok = 'yes';
		let detail;
		try {
			detail = await work();
			tally[name][0]++;
		} catch (e) {
			ok = 'no';
			detail = String(e).replace(/["\s]+/g, ' ');
		}
		tally[name][1]++;
		appendFileSync(out, `${Math.round(start / 1000)},${name},${((Date.now() - start) / 1000).toFixed(1)},${ok},"${detail}"\n`);
	}
	await new Promise((r) => setTimeout(r, Math.max(0, Math.min(Number(pause) * 1000, end - Date.now()))));
} while (Date.now() < end);
for (const [name, [right, all]] of Object.entries(tally)) {
	console.log(`${right === all ? 'PASS' : 'FAIL'}  app, ${name}: ${right} of ${all} right`);
	if (right !== all) process.exitCode = 1;
}
