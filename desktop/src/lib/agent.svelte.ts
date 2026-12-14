// The agent as the app sees it: polled while the window is open, and paused while it is
// hidden so a closed lid or a minimised window costs nothing.

import { api, reason } from './api';
import type { Activity, Status } from './view';

const STATUS_EVERY = 1500;
const ACTIVITY_EVERY = 15_000;

class Agent {
	/** The last answer, kept while a later one fails. */
	status = $state<Status | null>(null);
	activity = $state<Activity | null>(null);
	/** No answer: not running, or between a reinstall's stop and start. */
	offline = $state(false);
	/** A service is installed on this computer; null until known. */
	installed = $state<boolean | null>(null);
	/** Set while `install` or `uninstall` runs, with what it does. */
	busy = $state<string | null>(null);
	error = $state<string | null>(null);

	#timer: ReturnType<typeof setTimeout> | undefined;
	#activityAt = 0;

	async refresh() {
		try {
			this.status = await api.status();
			this.offline = false;
			if (Date.now() - this.#activityAt > ACTIVITY_EVERY) {
				this.#activityAt = Date.now();
				this.activity = await api.activity();
			}
		} catch (e) {
			this.offline = reason(e) === 'offline' || this.offline;
			if (reason(e) === 'offline') this.installed = await api.installed().catch(() => null);
		}
		if (this.installed === null) this.installed = await api.installed().catch(() => null);
	}

	start() {
		const tick = async () => {
			if (!document.hidden) await this.refresh();
			this.#timer = setTimeout(tick, STATUS_EVERY);
		};
		document.addEventListener('visibilitychange', () => {
			if (!document.hidden) this.refresh();
		});
		tick();
	}

	stop() {
		clearTimeout(this.#timer);
	}

	/** Asks for the activity again on the next refresh. */
	touchActivity() {
		this.#activityAt = 0;
	}

	async setPaused(paused: boolean) {
		if (this.status) this.status.paused_here = paused;
		await this.#act(() => api.setPaused(paused));
	}

	async setPower(power: number) {
		if (this.status) this.status.power = power;
		await this.#act(() => api.setPower(power));
	}

	/** Installs the service with these options and waits until it answers. */
	async install(args: string[], doing: string) {
		this.busy = doing;
		this.error = null;
		try {
			await api.install(args);
			this.installed = true;
			// The service starts within a second or two; wait for it to answer.
			for (let i = 0; i < 40; i++) {
				await new Promise((r) => setTimeout(r, 250));
				try {
					this.status = await api.status();
					this.offline = false;
					break;
				} catch {
					/* not up yet */
				}
			}
			this.touchActivity();
			await this.refresh();
			return true;
		} catch (e) {
			this.error = reason(e);
			return false;
		} finally {
			this.busy = null;
		}
	}

	async uninstall() {
		this.busy = 'Премахва агента…';
		this.error = null;
		try {
			await api.uninstall();
			this.installed = false;
			this.status = null;
			this.activity = null;
			this.offline = true;
		} catch (e) {
			this.error = reason(e);
		} finally {
			this.busy = null;
		}
	}

	async #act(f: () => Promise<void>) {
		this.error = null;
		try {
			await f();
		} catch (e) {
			this.error = reason(e);
		}
		await this.refresh();
	}
}

export const agent = new Agent();
