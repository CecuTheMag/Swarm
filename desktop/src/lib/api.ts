// The app's calls, answered by its Rust side (src-tauri/src/main.rs). Opened in a plain
// browser (`pnpm dev`, for design work), a stand-in agent answers instead: `?state=`
// welcome | computing | waiting | paused | offline picks what it shows.

import { type Activity, type Status, DEFAULTS, toArgs } from './view';

/**
 * An older agent's answer filled in where it says less (before spec 0030 it had no
 * options, computer or recent units): the app still shows what it can.
 */
function complete(s: Status): Status {
	const setup = s.setup;
	return {
		...s,
		recent: s.recent ?? [],
		setup: {
			...setup,
			args:
				setup.args ??
				toArgs({
					...DEFAULTS,
					url: setup.url,
					join: setup.network,
					power: setup.power,
					telemetry: setup.telemetry
				}),
			started_at: setup.started_at ?? 0,
			model: setup.model ?? null,
			machine: setup.machine ?? {
				cpu: null,
				cores: setup.threads,
				memory_bytes: 0,
				os: null,
				arch: ''
			}
		}
	};
}

export const inApp = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
	if (inApp) {
		const { invoke } = await import('@tauri-apps/api/core');
		return invoke<T>(cmd, args);
	}
	const { standIn } = await import('./stand-in');
	return standIn<T>(cmd, args ?? {});
}

/** What went wrong, from a failed call: the Rust side answers with a string. */
export const reason = (e: unknown) => (typeof e === 'string' ? e : String(e));

export const api = {
	status: () => call<Status>('status').then(complete),
	/** The ledger; an empty one from an agent too old to keep it. */
	activity: () =>
		call<Activity>('activity').catch((e) => {
			if (reason(e) === 'status 404') return { hours: [], total: { units: 0, accepted: 0, compute_ms: 0 }, since: null };
			throw e;
		}),
	setPaused: (paused: boolean) => call<void>('set_paused', { paused }),
	setPower: (power: number) => call<void>('set_power', { power }),
	joinInfo: (url: string, code: string) =>
		call<{ name: string; approval: boolean }>('join_info', { url, code }),
	networkStats: (url: string) =>
		call<{ units_decided: number; jobs_done: number; devices: number }>('network_stats', { url }),
	installed: () => call<boolean>('installed'),
	install: (args: string[]) => call<string>('install', { args }),
	uninstall: () => call<string>('uninstall'),
	openPage: (url: string) => call<void>('open_page', { url })
};
