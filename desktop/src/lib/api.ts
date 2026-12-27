// The app's calls, answered by its Rust side (src-tauri/src/main.rs). Opened in a plain
// browser (`pnpm dev`, for design work), a stand-in agent answers instead: `?state=`
// welcome | computing | waiting | paused | offline picks what it shows.

import type { Incident } from '$web/lib/protocol/Incident';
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
	/** Self-healing's incidents, newest first (spec 0034). */
	heal: () => call<Incident[]>('heal'),
	setPaused: (paused: boolean) => call<void>('set_paused', { paused }),
	setPower: (power: number) => call<void>('set_power', { power }),
	joinInfo: (url: string, code: string) =>
		call<{ name: string; approval: boolean }>('join_info', { url, code }),
	networkStats: (url: string) =>
		call<{ units_decided: number; jobs_done: number; devices: number }>('network_stats', { url }),
	installed: () => call<boolean>('installed'),
	install: (args: string[]) => call<string>('install', { args }),
	uninstall: () => call<string>('uninstall'),
	openPage: (url: string) => call<void>('open_page', { url }),

	// The account (spec 0031): the site's sessions, kept by the app's Rust side.
	signIn: (server: string, email: string, password: string, code?: string) =>
		call<Session>('sign_in', { server, email, password, code: code ?? null }),
	session: () => call<Session | null>('session'),
	signOut: () => call<void>('sign_out'),
	get: <T>(path: string) => call<T>('api', { method: 'GET', path }),
	send: <T>(method: 'POST' | 'PATCH' | 'PUT' | 'DELETE', path: string, body?: unknown) =>
		call<T>('api', { method, path, body: body ?? {} }),
	image: (path: string) => call<string>('api_image', { path }),
	/**
	 * One turn, streamed (spec 0033): `onPiece` gets each piece of the answer (`content`,
	 * `reasoning_content`) while the device writes; the promise, the whole answer.
	 */
	chat: async (
		id: string,
		network: string,
		body: unknown,
		onPiece: (delta: { content?: string; reasoning_content?: string }) => void
	) => {
		if (!inApp) return call<unknown>('chat', { id, network, body, onPiece });
		const { listen } = await import('@tauri-apps/api/event');
		const stop = await listen<{ id: string; delta: { content?: string; reasoning_content?: string } }>(
			'chat-piece',
			(e) => {
				if (e.payload.id === id) onPiece(e.payload.delta);
			}
		);
		try {
			return await call<unknown>('chat', { id, network, body });
		} finally {
			stop();
		}
	},
	chatCancel: (id: string) => call<void>('chat_cancel', { id }),
	models: (network: string) =>
		call<{ data: { id: string }[] }>('models', { network }).then((r) => r.data.map((m) => m.id)),

	// The coding agent's projects, tools and conversations (spec 0032).
	projects: () => call<string[]>('project_list'),
	addProject: (path: string) => call<string>('project_add', { path }),
	removeProject: (path: string) => call<void>('project_remove', { path }),
	tool: (project: string, name: string, args: unknown, id: string) =>
		call<Record<string, unknown>>('tool', { project, name, args, id }),
	toolStop: (id: string) => call<void>('tool_stop', { id }),
	undo: (project: string, changes: Before[]) => call<void>('undo', { project, changes }),
	saveConversation: (id: string, value: unknown) =>
		call<void>('conversation_save', { id, value }),
	loadConversation: <T>(id: string) => call<T>('conversation_load', { id }),
	deleteConversation: (id: string) => call<void>('conversation_delete', { id }),
	conversations: () => call<ConversationInfo[]>('conversation_list')
};

export interface Me {
	id: string;
	email: string;
	name: string;
	is_admin: boolean;
}

export interface Session {
	server: string;
	me: Me;
}

/** A file as it was before the agent changed it; `text` null when it did not exist. */
export interface Before {
	path: string;
	text: string | null;
}

export interface ConversationInfo {
	id: string;
	title: string;
	project: string;
	network: string;
	updated: number;
}

/** The folder picker, in the app; a prompt for a path in a plain browser. */
export async function pickFolder(): Promise<string | null> {
	if (inApp) {
		const { open } = await import('@tauri-apps/plugin-dialog');
		const r = await open({ directory: true, multiple: false, title: 'Папка на проекта' });
		return typeof r === 'string' ? r : null;
	}
	return '/Users/demo/projects/primes';
}
