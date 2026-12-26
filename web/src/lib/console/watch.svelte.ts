// „Кажи ми, когато е готово“ (spec 0046): jobs this browser waits for. Any open page of
// the console asks after them; the list is kept in this browser.

import { api, isMissing } from '#lib/api.ts';
import type { JobSummary } from '#lib/protocol/JobSummary.ts';

export interface Watched {
	network: string;
	job: string;
	/** What the person calls it: „Разписание · СУ Ботев“. */
	name: string;
	/** Where its result is. */
	path: string;
}

export interface Ended extends Watched {
	how: 'done' | 'stopped' | 'failed' | 'gone';
}

const KEY = 'swarm.watch';
const EVERY = 10_000;

export const endedText: Record<Ended['how'], string> = {
	done: 'Готово',
	stopped: 'Спряно',
	failed: 'Не успя',
	gone: 'Задачата е изтрита'
};

/** How a job ended, or null while it has not. */
export function howEnded(job: Pick<JobSummary, 'status' | 'error'>): Ended['how'] | null {
	if (job.status === 'done') return 'done';
	if (job.status === 'failed') return job.error === 'cancelled' ? 'stopped' : 'failed';
	return null;
}

/** The kept list; whatever else is found under the key counts as none. */
export function parseWatched(text: string | null): Watched[] {
	try {
		const list: unknown = JSON.parse(text ?? '[]');
		if (!Array.isArray(list)) return [];
		return list.filter(
			(w): w is Watched =>
				['network', 'job', 'name', 'path'].every((k) => typeof w?.[k] === 'string') &&
				// Only pages of this site: the path becomes a link.
				/^\/(?![/\\])/.test(w.path)
		);
	} catch {
		return [];
	}
}

class Watch {
	list = $state<Watched[]>([]);
	/** What ended since the page was opened, until it is read. */
	ended = $state<Ended[]>([]);

	has(job: string) {
		return this.list.some((w) => w.job === job);
	}

	#read() {
		this.list = parseWatched(localStorage.getItem(KEY));
	}

	#write(list: Watched[]) {
		localStorage.setItem(KEY, JSON.stringify(list));
		this.list = list;
	}

	/** Called from the button's press: browsers ask only then. */
	async add(watched: Watched) {
		this.#read();
		if (!this.has(watched.job)) this.#write([...this.list, watched]);
		if (typeof Notification === 'undefined') return;
		if (Notification.permission === 'default') await Notification.requestPermission();
	}

	remove(job: string) {
		this.#read();
		this.#write(this.list.filter((w) => w.job !== job));
	}

	read(job: string) {
		this.ended = this.ended.filter((w) => w.job !== job);
	}

	/** Asks after the jobs until the returned function is called. */
	start(): () => void {
		const ask = () => void this.#ask();
		const stored = (e: StorageEvent) => e.key === KEY && this.#read();
		this.#read();
		ask();
		const timer = setInterval(ask, EVERY);
		window.addEventListener('storage', stored);
		return () => {
			clearInterval(timer);
			window.removeEventListener('storage', stored);
		};
	}

	async #ask() {
		this.#read();
		for (const watched of this.list) {
			let how: Ended['how'] | null;
			try {
				how = howEnded(
					await api<JobSummary>(`/api/networks/${watched.network}/jobs/${watched.job}`)
				);
			} catch (e) {
				// No connection, or signed out: asked again next time.
				if (!isMissing(e)) continue;
				how = 'gone';
			}
			if (how) await this.#end({ ...watched, how });
		}
	}

	async #end(ended: Ended) {
		// Of several open tabs the first to take it off the list tells it.
		const first = () => {
			this.#read();
			if (!this.has(ended.job)) return false;
			this.remove(ended.job);
			return true;
		};
		const mine = navigator.locks ? await navigator.locks.request(KEY, first) : first();
		if (!mine) return;
		this.ended = [...this.ended, ended];
		notify(ended);
	}
}

function notify(ended: Ended) {
	if (typeof Notification === 'undefined' || Notification.permission !== 'granted') return;
	try {
		const shown = new Notification(endedText[ended.how], {
			body: ended.name,
			icon: '/icon-192.png',
			tag: ended.job
		});
		shown.onclick = () => {
			window.focus();
			location.assign(ended.path);
			shown.close();
		};
	} catch {
		// Chrome on Android allows them only from a service worker; the line at the bottom
		// of the page says it.
	}
}

export const watch = new Watch();
