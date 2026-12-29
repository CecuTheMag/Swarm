// What the app shows, worked out from the agent's answers: pure functions, tested in
// view.spec.ts. The agent's JSON is described by the types below (crates/agent/src/status.rs).

export type Hold =
	| { reason: 'paused_here' }
	| { reason: 'user_active'; idle_s: number; needed_s: number }
	| { reason: 'low_battery'; charge: number }
	| { reason: 'screen_in_use' }
	| { reason: 'metered' };

export interface Finished {
	template: string;
	at_ms: number;
	compute_ms: number;
	accepted: boolean;
}

export interface Machine {
	cpu: string | null;
	cores: number;
	memory_bytes: number;
	os: string | null;
	arch: string;
}

export interface Setup {
	version: string;
	url: string;
	network: string | null;
	power: number;
	threads: number;
	gpu: string | null;
	gpu_templates: string[];
	when: string;
	telemetry: boolean;
	args: string[];
	started_at: number;
	machine: Machine;
	model: string | null;
}

export interface Status {
	setup: Setup;
	/** What the network calls this computer (spec 0071); older agents do not say. */
	number?: number | null;
	name?: string | null;
	connected: boolean;
	computing: number;
	completed: number;
	accepted: number;
	network_power: number;
	control: { state?: string } | null;
	hold: Hold | null;
	paused_here: boolean;
	power: number;
	update: string | null;
	recent: Finished[];
}

export interface Counts {
	units: number;
	accepted: number;
	compute_ms: number;
}

export interface Activity {
	hours: (Counts & { hour: number })[];
	total: Counts;
	since: number | null;
}

/** The agent's state in one word, for colour and the sidebar. */
export type Tone = 'computing' | 'ready' | 'waiting' | 'paused' | 'connecting';

export interface Described {
	tone: Tone;
	/** A short title: „Изчислява“. */
	title: string;
	/** One sentence on why, or null. */
	detail: string | null;
}

const minutes = (s: number) => Math.max(1, Math.round(s / 60));

/** What the agent does now, in plain Bulgarian. */
export function describe(s: Status): Described {
	if (s.paused_here)
		return {
			tone: 'paused',
			title: 'На пауза',
			detail: 'Спряхте го от този компютър. Продължава, когато натиснете „Продължи“.'
		};
	const h = s.hold;
	if (h?.reason === 'user_active') {
		const left = Math.max(0, h.needed_s - h.idle_s);
		return {
			tone: 'waiting',
			title: 'Изчаква',
			detail: `Компютърът се ползва. Започва ${minutes(h.needed_s)} мин след последното докосване${
				h.idle_s > 30 ? `, след още ${minutes(left)} мин.` : '.'
			}`
		};
	}
	if (h?.reason === 'low_battery')
		return {
			tone: 'waiting',
			title: 'Изчаква',
			detail: `Батерията е ${Math.round(h.charge * 100)} %. Продължава на зарядно или над прага.`
		};
	if (h?.reason === 'screen_in_use')
		return {
			tone: 'waiting',
			title: 'Изчаква',
			detail: 'Програма държи екрана включен: филм, игра, презентация или разговор.'
		};
	if (h?.reason === 'metered')
		return {
			tone: 'waiting',
			title: 'Изчаква',
			detail: 'Връзката е с ограничен трафик: мобилни данни или споделена от телефон.'
		};
	if (!s.connected) return { tone: 'connecting', title: 'Свързва се', detail: null };
	switch (s.control?.state) {
		case 'paused_by_owner':
			return {
				tone: 'paused',
				title: 'Спрян от мрежата',
				detail: 'Собственикът на мрежата е спрял това устройство.'
			};
		case 'network_paused':
			return { tone: 'paused', title: 'Мрежата е на пауза', detail: null };
		case 'outside_hours':
			return {
				tone: 'waiting',
				title: 'Извън работното време',
				detail: 'Мрежата работи само в определени часове.'
			};
		case 'pending_approval':
			return {
				tone: 'waiting',
				title: 'Чака одобрение',
				detail: 'Собственикът на мрежата трябва да одобри този компютър.'
			};
	}
	if (s.computing > 0)
		return {
			tone: 'computing',
			title: 'Изчислява',
			detail: `${s.computing} ${s.computing === 1 ? 'част' : 'части'} в момента.`
		};
	return { tone: 'ready', title: 'Готов', detail: 'Свързан е и чака следващата част.' };
}

/** Kinds of work, as the site names them. */
const KINDS: Record<string, string> = {
	pi: 'Числото π',
	pt: 'Изображение',
	nn: 'Невронна мрежа',
	tt: 'Разписание',
	sw: 'Последователности',
	ai: 'Текст с ИИ',
	pytest: 'Проверка на код',
	code: 'Писане на код',
	chat: 'Разговор с модел',
	program: 'Програма'
};

export const kindName = (t: string) => KINDS[t] ?? t;

/** Icons for kinds of work, from the site's set. */
export const kindIcon = (t: string) =>
	(
		({
			pi: 'atom',
			pt: 'image',
			nn: 'network',
			tt: 'school',
			sw: 'dna',
			ai: 'chip',
			pytest: 'check',
			code: 'code',
			chat: 'chip',
			program: 'code'
		}) as const
	)[t] ?? 'grid';

/** A number the Bulgarian way: `12 400`, `5,6`. */
export const num = (n: number, digits = 0) =>
	n.toLocaleString('bg-BG', { maximumFractionDigits: digits, minimumFractionDigits: 0 });

/** A duration for people: `0,8 с`, `42 с`, `3 мин`, `1 ч 12 мин`. */
export function duration(ms: number): string {
	const s = ms / 1000;
	if (s < 10) return `${num(s, 1)} с`;
	if (s < 60) return `${Math.round(s)} с`;
	const m = Math.round(s / 60);
	if (m < 60) return `${m} мин`;
	const h = Math.floor(m / 60);
	return m % 60 ? `${h} ч ${m % 60} мин` : `${h} ч`;
}

/** Bytes as gigabytes: `32 GB`. */
export const memory = (bytes: number) => `${num(bytes / 2 ** 30, bytes < 10 * 2 ** 30 ? 1 : 0)} GB`;

/** A time of day, or a date and time when not today. */
export function when(ms: number, now = Date.now()): string {
	const d = new Date(ms);
	const t = d.toLocaleTimeString('bg-BG', { hour: '2-digit', minute: '2-digit' });
	return new Date(now).toDateString() === d.toDateString()
		? t
		: `${d.toLocaleDateString('bg-BG', { day: 'numeric', month: 'short' })}, ${t}`;
}

const HOUR = 3600;

/** One bar of a chart. */
export interface Bar {
	/** Its start, Unix seconds. */
	at: number;
	counts: Counts;
}

/**
 * The last `n` hours (or days, `step` = 86 400 s, from local midnight), oldest first,
 * every one present even when nothing happened in it.
 */
export function series(a: Activity, n: number, step: number, now = Date.now() / 1000): Bar[] {
	let end: number;
	if (step >= 86_400) {
		const d = new Date(now * 1000);
		d.setHours(0, 0, 0, 0);
		end = d.getTime() / 1000;
	} else end = now - (now % HOUR);
	const bars: Bar[] = [];
	for (let i = n - 1; i >= 0; i--)
		bars.push({ at: end - i * step, counts: { units: 0, accepted: 0, compute_ms: 0 } });
	for (const h of a.hours) {
		const i = Math.floor((h.hour - bars[0].at) / step);
		if (i < 0 || i >= n) continue;
		const c = bars[i].counts;
		c.units += h.units;
		c.accepted += h.accepted;
		c.compute_ms += h.compute_ms;
	}
	return bars;
}

/** The counts since local midnight. */
export function today(a: Activity, now = Date.now() / 1000): Counts {
	return series(a, 1, 86_400, now)[0].counts;
}

/** The share of units accepted, as a percentage, or null without units. */
export const acceptedShare = (c: Counts) =>
	c.units ? Math.round((100 * c.accepted) / c.units) : null;

/** The options the app lets people change, read from the agent's command line. */
export interface Options {
	url: string;
	join: string | null;
	power: number;
	when: 'idle' | 'always';
	idleMinutes: number;
	batteryMin: number;
	cpuOnly: boolean;
	ignoreMetered: boolean;
	ignoreScreen: boolean;
	telemetry: boolean;
	noUpdates: boolean;
	/** Everything else the agent was started with, given back unchanged (the model…). */
	rest: string[];
}

export const PUBLIC_URL = 'wss://swarmrelay.duckdns.org/ws/worker';

export const DEFAULTS: Options = {
	url: PUBLIC_URL,
	join: null,
	power: 75,
	when: 'idle',
	idleMinutes: 5,
	batteryMin: 30,
	cpuOnly: false,
	ignoreMetered: false,
	ignoreScreen: false,
	telemetry: false,
	noUpdates: false,
	rest: []
};

/** Options that take a value (`run --help`). */
const VALUED = new Set([
	'--url',
	'--join',
	'--power',
	'--threads',
	'--when',
	'--idle-minutes',
	'--battery-min',
	'--status-port',
	'--model',
	'--llama-server',
	'--context',
	'--ca',
	'--update-every',
	'--telemetry-every'
]);

/** Options the app never passes on: the API's port it reads, and test switches. */
const DROPPED = new Set(['--status-port', '--update-every', '--telemetry-every']);

export function parseArgs(args: string[]): Options {
	const o: Options = { ...DEFAULTS, rest: [] };
	for (let i = 0; i < args.length; i++) {
		const [flag, inline] = args[i].includes('=') ? args[i].split(/=(.*)/s, 2) : [args[i], null];
		const takes = VALUED.has(flag);
		const value = takes ? (inline ?? args[++i] ?? '') : null;
		switch (flag) {
			case '--url':
				o.url = value!;
				break;
			case '--join':
				o.join = value || null;
				break;
			case '--power':
				o.power = Number(value) || DEFAULTS.power;
				break;
			case '--when':
				o.when = value === 'always' ? 'always' : 'idle';
				break;
			case '--idle-minutes':
				o.idleMinutes = Number(value) || DEFAULTS.idleMinutes;
				break;
			case '--battery-min':
				o.batteryMin = Number(value);
				break;
			case '--cpu-only':
				o.cpuOnly = true;
				break;
			case '--ignore-metered':
				o.ignoreMetered = true;
				break;
			case '--ignore-screen':
				o.ignoreScreen = true;
				break;
			case '--telemetry':
				o.telemetry = true;
				break;
			case '--no-updates':
				o.noUpdates = true;
				break;
			default:
				if (DROPPED.has(flag)) break;
				o.rest.push(args[i - (takes && inline === null ? 1 : 0)]);
				if (takes && inline === null) o.rest.push(value!);
		}
	}
	return o;
}

/** The command line for `swarm-agent install`. */
export function toArgs(o: Options): string[] {
	const a = ['--url', o.url];
	if (o.join) a.push('--join', o.join);
	a.push(
		'--power',
		String(o.power),
		'--when',
		o.when,
		'--idle-minutes',
		String(o.idleMinutes),
		'--battery-min',
		String(o.batteryMin)
	);
	if (o.cpuOnly) a.push('--cpu-only');
	if (o.ignoreMetered) a.push('--ignore-metered');
	if (o.ignoreScreen) a.push('--ignore-screen');
	// Telemetry goes to a network's administrator only: never on the public network.
	if (o.telemetry && o.join) a.push('--telemetry');
	if (o.noUpdates) a.push('--no-updates');
	return [...a, ...o.rest];
}

/** A join code from what someone pasted: the code itself or a join link. */
export function joinCode(text: string): string | null {
	const t = text.trim();
	const m = t.match(/\/join\/([A-Za-z0-9]+)/) ?? t.match(/^([A-Za-z0-9]{4,64})$/);
	return m ? m[1] : null;
}

/** Two option sets differ in something the service would notice. */
export const changed = (a: Options, b: Options) =>
	JSON.stringify(toArgs(a)) !== JSON.stringify(toArgs(b));
