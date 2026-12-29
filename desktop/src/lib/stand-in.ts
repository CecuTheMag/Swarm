// A stand-in agent for working on the interface in a plain browser: plausible answers,
// nothing real. The app itself never loads this file.

import type { Activity, Finished, Status } from './view';
import { DEFAULTS, parseArgs, toArgs } from './view';

const scene = new URLSearchParams(location.search).get('state') ?? 'computing';
let installed = scene !== 'welcome';
let paused = scene === 'paused';
let power = 75;
let args = toArgs({ ...DEFAULTS, join: null });
const started = Date.now() / 1000 - 3 * 3600;

const kinds = ['pi', 'pt', 'nn', 'sw', 'tt', 'pytest'];
const now = Date.now();
const recent: Finished[] = Array.from({ length: 14 }, (_, i) => ({
	template: kinds[(i * 7) % kinds.length],
	at_ms: now - i * 47_000 - 9000,
	compute_ms: 900 + ((i * 3779) % 21000),
	accepted: i !== 5
}));

function activity(): Activity {
	const hours = [];
	const h0 = Math.floor(Date.now() / 3_600_000) * 3600;
	for (let i = 0; i < 24 * 30; i++) {
		const hour = h0 - i * 3600;
		const local = new Date(hour * 1000).getHours();
		// Evenings and nights, when nobody uses the computer.
		const busy = local >= 18 || local < 7 ? 1 : local >= 12 && local < 14 ? 0.5 : 0.08;
		const wave = 0.6 + 0.4 * Math.sin(i / 9) * Math.cos(i / 31);
		const units = Math.round(busy * wave * 160 * ((i * 2654435761) % 7 > 1 ? 1 : 0.3));
		if (!units) continue;
		hours.push({
			hour,
			units,
			accepted: units - Math.round(units * 0.012),
			compute_ms: units * 21_000
		});
	}
	hours.reverse();
	const total = hours.reduce(
		(t, h) => ({
			units: t.units + h.units,
			accepted: t.accepted + h.accepted,
			compute_ms: t.compute_ms + h.compute_ms
		}),
		{ units: 0, accepted: 0, compute_ms: 0 }
	);
	return { hours, total, since: hours[0]?.hour ?? null };
}

function status(): Status {
	const o = parseArgs(args);
	return {
		setup: {
			version: '0.1.1',
			url: o.url,
			network: o.join,
			power: o.power,
			threads: 10,
			gpu: 'Apple M1 Max',
			gpu_templates: ['pi', 'pt', 'nn', 'sw'],
			when: '',
			telemetry: o.telemetry,
			args,
			started_at: started,
			machine: {
				cpu: 'Apple M1 Max',
				cores: 10,
				memory_bytes: 32 * 2 ** 30,
				os: 'macOS 26.2',
				arch: 'aarch64'
			},
			model: null
		},
		number: 7,
		name: null,
		connected: true,
		computing: scene === 'computing' && !paused ? 6 : 0,
		completed: 412,
		accepted: 407,
		network_power: 100,
		control: null,
		hold: paused
			? { reason: 'paused_here' }
			: scene === 'waiting'
				? { reason: 'user_active', idle_s: 70, needed_s: 300 }
				: null,
		paused_here: paused,
		power,
		update: null,
		recent
	};
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

// The account side: one admin with a school's network and the public one.
let signedIn = new URLSearchParams(location.search).has('signed');
const me = { id: 'a', email: 'teacher@school.bg', name: 'Мария Петрова', is_admin: false };
const LAB = '0193b7a0-0000-7000-8000-000000000012';
const networks = [
	{ id: LAB, name: 'ПМГ „Гео Милев“ · кабинет 12', join_code: '344tbkag7c', role: 'owner', join_mode: 'open', max_power: 100, hours: null, paused: false, lend_idle: false, public: false, devices_online: 14, devices_total: 16, created_at: 0 },
	{ id: '00000000-0000-0000-0000-000000000001', name: 'Общата мрежа', join_code: 'public', role: 'viewer', join_mode: 'open', max_power: 100, hours: null, paused: false, lend_idle: false, public: true, devices_online: 58, devices_total: 300, created_at: 0 }
];
const t0 = Date.now() / 1000;
const jobs: Record<string, unknown>[] = [
	{ id: 'j1', network_id: LAB, template: 'pt', status: 'running', params: {}, units_total: 240, units_done: 151, result: null, error: null, quorum: 2, owner_network_id: null, created_at: t0 - 300, finished_at: null },
	{ id: 'j2', network_id: LAB, template: 'pi', status: 'done', params: {}, units_total: 64, units_done: 64, result: { inside: 1, total: 1073741824, pi: 3.14159013 }, error: null, quorum: 2, owner_network_id: null, created_at: t0 - 3600, finished_at: t0 - 3500 },
	{ id: 'j3', network_id: LAB, template: 'ai', status: 'done', params: { prompts: ['Какво е фотосинтеза?', 'Кой е написал „Под игото“?'] }, units_total: 2, units_done: 2, result: { model: 'SmolLM2 360M', answers: [{ text: 'Процесът, при който растенията превръщат светлината в химична енергия.', tokens: 20 }, { text: 'Иван Вазов.', tokens: 4 }] }, error: null, quorum: 2, owner_network_id: null, created_at: t0 - 7200, finished_at: t0 - 7100 },
	{ id: 'j4', network_id: LAB, template: 'nn', status: 'done', params: {}, units_total: 36, units_done: 36, result: { dataset: 'mnist', validation: 1000, rows: [{ config: 1, hidden: 128, layers: 2, learning_rate: 0.1, batch: 32, runs: 2, accuracy: 0.962, min: 0.96, max: 0.964 }, { config: 2, hidden: 64, layers: 2, learning_rate: 0.1, batch: 32, runs: 2, accuracy: 0.951, min: 0.95, max: 0.952 }] }, error: null, quorum: 2, owner_network_id: null, created_at: t0 - 86000, finished_at: t0 - 85000 }
];
let projects = ['/Users/demo/projects/primes'];
const conversations: Record<string, unknown> = {};
let chatStep = 0;
const say = (content: string) => ({ choices: [{ message: { content } }] });
const use = (name: string, args: unknown) => ({
	choices: [{ message: { content: null, tool_calls: [{ id: `c${Date.now()}`, type: 'function', function: { name, arguments: JSON.stringify(args) } }] } }]
});
const SCRIPT = [
	() => use('list_files', {}),
	() => use('write_file', { path: 'primes.py', content: 'def is_prime(n: int) -> bool:\n    if n < 2:\n        return False\n    i = 2\n    while i * i <= n:\n        if n % i == 0:\n            return False\n        i += 1\n    return True\n' }),
	() => use('write_file', { path: 'test_primes.py', content: 'from primes import is_prime\n\n\ndef test_small():\n    assert [n for n in range(20) if is_prime(n)] == [2, 3, 5, 7, 11, 13, 17, 19]\n' }),
	() => use('run_command', { command: 'python3 -m pytest -q' }),
	() => say('Готово. Написах `is_prime` в **primes.py** и тест в **test_primes.py**; тестът минава.\n\n- проверката спира при корен квадратен от n\n- 0 и 1 не са прости')
];

export async function standIn<T>(cmd: string, a: Record<string, unknown>): Promise<T> {
	await wait(cmd === 'install' || cmd === 'uninstall' ? 1400 : 60);
	const offline = scene === 'offline' || !installed;
	switch (cmd) {
		case 'status':
			if (offline) throw 'offline';
			return status() as T;
		case 'activity':
			if (offline) throw 'offline';
			return activity() as T;
		case 'heal':
			if (offline) throw 'offline';
			return [
				{
					id: 'b1',
					at: now - 26 * 60_000,
					check: 'python',
					symptom: 'SHA-256 of the runtime is not the pinned one',
					actions: ['python_refetch'],
					by: 'peer',
					cause: 'The download was cut short.',
					explanation:
						'Изтеглената среда за Python беше непълна. Агентът я изтегли отново и я провери.',
					healed: true,
					seconds: 41
				},
				{
					id: 'a1',
					at: now - 3 * 3_600_000,
					check: 'gpu',
					symptom: '3 GPU failures in 10 minutes: wgpu: Device lost',
					actions: ['gpu_off'],
					by: 'rule',
					healed: true,
					seconds: 1
				}
			] as T;
		case 'set_paused':
			paused = a.paused as boolean;
			return undefined as T;
		case 'set_power':
			power = a.power as number;
			return undefined as T;
		case 'join_info':
			if (String(a.code).toLowerCase() === '344tbkag7c')
				return { name: 'Компютърен кабинет 12', approval: false } as T;
			throw 'unknown';
		case 'network_stats':
			return { units_decided: 84_768, jobs_done: 46, devices: 58 } as T;
		case 'installed':
			return installed as T;
		case 'install':
			installed = true;
			args = a.args as string[];
			power = parseArgs(args).power;
			return 'Installed.' as T;
		case 'uninstall':
			installed = false;
			return 'Removed.' as T;
		case 'open_page':
			window.open(String(a.url), '_blank');
			return undefined as T;
		case 'session':
			return (signedIn ? { server: 'https://swarmrelay.duckdns.org', me } : null) as T;
		case 'sign_in':
			if (a.password !== 'parola1234') throw '400: wrong email or password';
			if (String(a.email).startsWith('admin') && !a.code) throw '428: a code is needed';
			signedIn = true;
			return { server: 'https://swarmrelay.duckdns.org', me } as T;
		case 'sign_out':
			signedIn = false;
			return undefined as T;
		case 'api': {
			const path = String(a.path);
			if (path === '/api/networks') return networks as T;
			if (path.endsWith('/jobs') && a.method === 'GET') {
				const j = jobs[0] as { units_done: number; units_total: number; status: string };
				if (j.status === 'running') j.units_done = Math.min(j.units_total, j.units_done + 3);
				if (j.units_done === j.units_total) j.status = 'done';
				return jobs as T;
			}
			if (path.endsWith('/jobs') && a.method === 'POST') {
				const b = a.body as { template: string; params: unknown };
				const job = { id: `j${jobs.length + 1}`, network_id: LAB, template: b.template, status: 'running', params: b.params, units_total: 64, units_done: 0, result: null, error: null, quorum: 2, owner_network_id: null, created_at: Date.now() / 1000, finished_at: null };
				jobs.unshift(job);
				return job as T;
			}
			return {} as T;
		}
		case 'api_image':
			return 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360"><defs><radialGradient id="g"><stop offset="0" stop-color="#ffc65a"/><stop offset="1" stop-color="#2a1a08"/></radialGradient></defs><rect width="640" height="360" fill="url(#g)"/></svg>') as T;
		case 'models':
			return { data: [{ id: 'qwen4-35b-a3b-ud-iq2_xxs' }] } as T;
		case 'chat': {
			await wait(900);
			const answer = SCRIPT[Math.min(chatStep++, SCRIPT.length - 1)]();
			// As the coordinator streams (spec 0033): the text in pieces, then the whole.
			const text = (answer.choices[0].message as { content?: string | null }).content;
			const onPiece = a.onPiece as ((d: { content?: string }) => void) | undefined;
			if (text && onPiece)
				for (const word of text.split(/(?<= )/)) {
					onPiece({ content: word });
					await wait(70);
				}
			return answer as T;
		}
		case 'chat_cancel':
		case 'tool_stop':
			return undefined as T;
		case 'project_list':
			return projects as T;
		case 'project_add':
			projects = [String(a.path), ...projects.filter((p) => p !== a.path)];
			return a.path as T;
		case 'project_remove':
			projects = projects.filter((p) => p !== a.path);
			return undefined as T;
		case 'tool': {
			await wait(400);
			const args = a.args as Record<string, string>;
			if (a.name === 'list_files') return { files: ['README.md'] } as T;
			if (a.name === 'write_file') return { before: { path: args.path, text: null } } as T;
			if (a.name === 'run_command') return { code: 0, output: '.\n1 passed in 0.02s', shortened: false, timed_out: false, stopped: false, millis: 640 } as T;
			return { text: '' } as T;
		}
		case 'undo':
			return undefined as T;
		case 'conversation_save':
			conversations[String(a.id)] = a.value;
			return undefined as T;
		case 'conversation_load':
			return conversations[String(a.id)] as T;
		case 'conversation_delete':
			delete conversations[String(a.id)];
			return undefined as T;
		case 'conversation_list':
			return Object.values(conversations).map((c) => {
				const v = c as Record<string, unknown>;
				return { id: v.id, title: v.title, project: v.project, network: v.network, updated: v.updated };
			}) as T;
	}
	throw `no such call: ${cmd}`;
}
