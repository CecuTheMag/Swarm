/**
 * The hive's secrets: small hidden delights, collected per browser. None of them changes
 * what the site does; each one, found for the first time, says so in a toast and counts
 * towards the six. Finding all six turns the mark golden for good.
 */

export type SecretId = 'konami' | 'buzz' | 'queen' | 'cell' | 'lost' | 'hold';

export const SECRETS: Record<SecretId, { title: string; text: string }> = {
	konami: { title: 'Роякът се събра', text: '↑↑↓↓←→←→BA — класиката още работи.' },
	buzz: { title: 'Ж-ж-ж', text: 'Някой ви чу да бръмчите.' },
	queen: { title: 'Царицата ви поздравява', text: 'Седем докосвания до знака на кошера.' },
	cell: {
		title: 'Скритата клетка',
		text: 'Във всяка пита има една клетка, която не е като другите.'
	},
	lost: { title: 'Изгубена пчела', text: 'Намерихте страница, която не съществува.' },
	hold: { title: 'Търпение на пчелар', text: 'Задържахте, докато медът потече.' }
};

const KEY = 'swarm-secrets';
const ORDER = Object.keys(SECRETS) as SecretId[];

export interface Toast {
	id: number;
	title: string;
	text: string;
	/** "3 / 6", when the toast is about a secret. */
	count?: string;
	tone?: 'secret' | 'info';
}

/** What the bee canvas should do next. */
export type BeeShow = { kind: 'swarm' | 'flyby' | 'burst'; x?: number; y?: number; at: number };

class Secrets {
	found = $state<SecretId[]>([]);
	toasts = $state<Toast[]>([]);
	show = $state<BeeShow | null>(null);
	private nextId = 0;
	private loaded = false;

	get keeper() {
		return this.found.length === ORDER.length;
	}

	load() {
		if (this.loaded || typeof window === 'undefined') return;
		this.loaded = true;
		try {
			const raw = JSON.parse(localStorage.getItem(KEY) ?? '[]');
			if (Array.isArray(raw)) this.found = ORDER.filter((id) => raw.includes(id));
		} catch {
			this.found = [];
		}
	}

	/** Marks a secret found; the first time, a toast. Every time, it may play its show. */
	reveal(id: SecretId) {
		this.load();
		const first = !this.found.includes(id);
		if (first) {
			this.found = ORDER.filter((s) => s === id || this.found.includes(s));
			try {
				localStorage.setItem(KEY, JSON.stringify(this.found));
			} catch {
				// Storage may be refused; the secret still counts until the page closes.
			}
		}
		const s = SECRETS[id];
		this.toast({
			title: s.title,
			text: first && this.keeper ? 'Всичките шест! Вече сте пазител на кошера.' : s.text,
			count: `${this.found.length} / ${ORDER.length}`,
			tone: 'secret'
		});
	}

	toast(t: Omit<Toast, 'id'>) {
		const id = this.nextId++;
		this.toasts = [...this.toasts.slice(-2), { ...t, id }];
		setTimeout(() => this.dismiss(id), 5200);
	}

	dismiss(id: number) {
		this.toasts = this.toasts.filter((t) => t.id !== id);
	}

	play(kind: BeeShow['kind'], x?: number, y?: number) {
		this.show = { kind, x, y, at: Date.now() };
	}
}

export const secrets = new Secrets();

const KONAMI = [
	'ArrowUp',
	'ArrowUp',
	'ArrowDown',
	'ArrowDown',
	'ArrowLeft',
	'ArrowRight',
	'ArrowLeft',
	'ArrowRight',
	'b',
	'a'
];
const WORDS = ['bzz', 'жжж', 'рояк', 'swarm'];

/** Listens for typed secrets anywhere on the page except in fields. Returns a stop. */
export function listenForKeys(): () => void {
	let keys: string[] = [];
	let typed = '';
	const onKey = (e: KeyboardEvent) => {
		const t = e.target as HTMLElement | null;
		if (t?.closest('input, textarea, select, [contenteditable]') || e.metaKey || e.ctrlKey) return;
		const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
		keys = [...keys, key].slice(-KONAMI.length);
		if (keys.length === KONAMI.length && keys.every((k, i) => k === KONAMI[i])) {
			keys = [];
			secrets.play('swarm');
			secrets.reveal('konami');
			return;
		}
		if (key.length !== 1) return;
		typed = (typed + key).slice(-8);
		if (WORDS.some((w) => typed.endsWith(w))) {
			typed = '';
			secrets.play('flyby');
			secrets.reveal('buzz');
		}
	};
	addEventListener('keydown', onKey);
	return () => removeEventListener('keydown', onKey);
}

/**
 * Calls `done` when the pointer is held on the node for `ms` without moving away, with a
 * `--hold` custom property (0–1) on the node meanwhile, for a filling animation.
 */
export function hold(node: HTMLElement, opts: { ms?: number; done: () => void }) {
	const ms = opts.ms ?? 1100;
	let start = 0;
	let frame = 0;
	let fired = false;
	const tick = (t: number) => {
		const k = Math.min(1, (t - start) / ms);
		node.style.setProperty('--hold', k.toFixed(3));
		if (k >= 1) {
			fired = true;
			node.style.setProperty('--hold', '0');
			opts.done();
			return;
		}
		frame = requestAnimationFrame(tick);
	};
	const down = (e: PointerEvent) => {
		if (e.button !== 0) return;
		fired = false;
		start = performance.now();
		frame = requestAnimationFrame(tick);
	};
	const cancel = () => {
		cancelAnimationFrame(frame);
		node.style.setProperty('--hold', '0');
	};
	// A completed hold is not also a click (no navigation after the secret).
	const click = (e: MouseEvent) => {
		if (fired) {
			e.preventDefault();
			e.stopPropagation();
			fired = false;
		}
	};
	const menu = (e: Event) => {
		if (frame) e.preventDefault();
	};
	node.addEventListener('pointerdown', down);
	node.addEventListener('pointerup', cancel);
	node.addEventListener('pointerleave', cancel);
	node.addEventListener('pointercancel', cancel);
	node.addEventListener('click', click, true);
	node.addEventListener('contextmenu', menu);
	return {
		destroy() {
			cancel();
			node.removeEventListener('pointerdown', down);
			node.removeEventListener('pointerup', cancel);
			node.removeEventListener('pointerleave', cancel);
			node.removeEventListener('pointercancel', cancel);
			node.removeEventListener('click', click, true);
			node.removeEventListener('contextmenu', menu);
		}
	};
}

/** Prints the hive to the developer console once, with a hint. */
export function greetConsole() {
	const comb = [
		'   __    __    __',
		' /    \\/    \\/    \\',
		' \\ __ /\\ __ /\\ __ /',
		' /    \\/ ** \\/    \\',
		' \\ __ /\\ __ /\\ __ /'
	].join('\n');
	console.log(`%c${comb}`, 'color:#ffb22e;font-family:monospace;line-height:1.1');
	console.log(
		'%cРояк%c — суперкомпютър от устройствата около нас. Отворен код (GPL-3.0).\nВ кошера има шест тайни. Първата е стара игра: ↑↑↓↓←→←→BA',
		'color:#ffb22e;font-weight:700;font-size:14px',
		'color:inherit'
	);
}
