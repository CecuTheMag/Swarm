import { describe as group, expect, it } from 'vitest';
import {
	type Activity,
	type Status,
	DEFAULTS,
	acceptedShare,
	changed,
	describe,
	duration,
	joinCode,
	parseArgs,
	series,
	toArgs,
	today
} from './view';

const status = (over: Partial<Status> = {}): Status => ({
	setup: {
		version: '0.1.1',
		url: 'wss://swarmrelay.duckdns.org/ws/worker',
		network: null,
		power: 75,
		threads: 10,
		gpu: null,
		gpu_templates: [],
		when: '',
		telemetry: false,
		args: [],
		started_at: 0,
		machine: { cpu: null, cores: 10, memory_bytes: 0, os: null, arch: 'aarch64' },
		model: null
	},
	connected: true,
	computing: 0,
	completed: 0,
	accepted: 0,
	network_power: 100,
	control: null,
	hold: null,
	paused_here: false,
	power: 75,
	update: null,
	recent: [],
	...over
});

group('describe', () => {
	it('puts the pause here first, then the rules, then the connection', () => {
		expect(describe(status({ paused_here: true, computing: 3 })).tone).toBe('paused');
		const w = describe(status({ hold: { reason: 'user_active', idle_s: 120, needed_s: 300 } }));
		expect(w.tone).toBe('waiting');
		expect(w.detail).toContain('Започва 5 мин след');
		expect(w.detail).toContain('след още 3 мин.');
		expect(describe(status({ connected: false })).tone).toBe('connecting');
		expect(describe(status({ control: { state: 'pending_approval' } })).title).toBe(
			'Чака одобрение'
		);
	});

	it('counts the units computing now', () => {
		expect(describe(status({ computing: 1 })).detail).toBe('1 част в момента.');
		expect(describe(status({ computing: 4 })).detail).toBe('4 части в момента.');
		expect(describe(status()).tone).toBe('ready');
	});

	it('says the battery in percent', () => {
		expect(describe(status({ hold: { reason: 'low_battery', charge: 0.21 } })).detail).toContain(
			'21 %'
		);
	});
});

group('activity', () => {
	// 14 December 2026, 15:20 local time.
	const now = new Date(2026, 11, 14, 15, 20).getTime() / 1000;
	const hour = (h: number) => new Date(2026, 11, 14, h).getTime() / 1000;
	const a: Activity = {
		hours: [
			{ hour: hour(15), units: 4, accepted: 4, compute_ms: 4000 },
			{ hour: hour(9), units: 6, accepted: 5, compute_ms: 9000 },
			{ hour: hour(9) - 86_400, units: 10, accepted: 10, compute_ms: 1000 }
		],
		total: { units: 20, accepted: 19, compute_ms: 14000 },
		since: hour(9) - 86_400
	};

	it('fills every hour of the last day, oldest first', () => {
		const bars = series(a, 24, 3600, now);
		expect(bars).toHaveLength(24);
		expect(bars[23].at).toBe(hour(15));
		expect(bars[23].counts.units).toBe(4);
		expect(bars[17].counts.units).toBe(6);
		expect(bars.reduce((n, b) => n + b.counts.units, 0)).toBe(10);
	});

	it('adds hours into local days', () => {
		const days = series(a, 30, 86_400, now);
		expect(days).toHaveLength(30);
		expect(days[29].counts.units).toBe(10);
		expect(days[28].counts.units).toBe(10);
		expect(today(a, now)).toEqual({ units: 10, accepted: 9, compute_ms: 13000 });
		expect(acceptedShare(today(a, now))).toBe(90);
		expect(acceptedShare({ units: 0, accepted: 0, compute_ms: 0 })).toBeNull();
	});
});

group('options', () => {
	const argv = [
		'--url',
		'wss://swarmrelay.duckdns.org/ws/worker',
		'--join',
		'344tbkag7c',
		'--power',
		'100',
		'--when',
		'always',
		'--idle-minutes',
		'5',
		'--battery-min',
		'30',
		'--status-port',
		'7710',
		'--model',
		'/models/qwen.gguf',
		'--llama-arg=--n-cpu-moe',
		'--llama-arg=99',
		'--ignore-screen',
		'--no-updates'
	];

	it('reads what the agent runs with and keeps what the app does not show', () => {
		const o = parseArgs(argv);
		expect(o.join).toBe('344tbkag7c');
		expect(o.when).toBe('always');
		expect(o.power).toBe(100);
		expect(o.ignoreScreen).toBe(true);
		expect(o.noUpdates).toBe(true);
		expect(o.rest).toEqual([
			'--model',
			'/models/qwen.gguf',
			'--llama-arg=--n-cpu-moe',
			'--llama-arg=99'
		]);
	});

	it('writes them back without the status port, and round-trips', () => {
		const back = toArgs(parseArgs(argv));
		expect(back).not.toContain('--status-port');
		expect(parseArgs(back)).toEqual(parseArgs(argv));
		expect(changed(parseArgs(argv), parseArgs(back))).toBe(false);
		expect(changed(parseArgs(argv), { ...parseArgs(argv), power: 50 })).toBe(true);
	});

	it('never sends telemetry from the public network', () => {
		expect(toArgs({ ...DEFAULTS, telemetry: true })).not.toContain('--telemetry');
		expect(toArgs({ ...DEFAULTS, join: 'abcd1234', telemetry: true })).toContain('--telemetry');
	});

	it('takes a join code or a join link', () => {
		expect(joinCode('  344tbkag7c ')).toBe('344tbkag7c');
		expect(joinCode('https://swarmrelay.duckdns.org/join/344tbkag7c')).toBe('344tbkag7c');
		expect(joinCode('not a code!')).toBeNull();
	});
});

group('duration', () => {
	it('reads like people say it', () => {
		expect(duration(800)).toBe('0,8 с');
		expect(duration(42_000)).toBe('42 с');
		expect(duration(180_000)).toBe('3 мин');
		expect(duration(72 * 60_000)).toBe('1 ч 12 мин');
		expect(duration(120 * 60_000)).toBe('2 ч');
	});
});
