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
	}
	throw `no such call: ${cmd}`;
}
