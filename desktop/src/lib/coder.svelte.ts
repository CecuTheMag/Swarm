// The coding agent's state for the screen (spec 0032): projects, conversations kept on
// this computer, the network's models, the turn in progress and the calls waiting for
// the person. The loop itself is in coder.ts.

import { api, reason, type ConversationInfo } from './api';
import { account } from './account.svelte';
import {
	type Conversation,
	type Mode,
	type ToolCall,
	titleOf,
	turn,
	undoSet
} from './coder';

const MODE = 'swarm-agent-mode';
const PROJECT = 'swarm-agent-project';

const platform = () =>
	/Mac/.test(navigator.userAgent) ? 'macOS' : /Win/.test(navigator.userAgent) ? 'Windows' : 'Linux';

class Coder {
	projects = $state<string[]>([]);
	project = $state<string | null>(localStorage.getItem(PROJECT));
	models = $state<string[] | null>(null);
	model = $state<string | null>(null);
	mode = $state<Mode>((localStorage.getItem(MODE) as Mode) ?? 'ask');
	list = $state<ConversationInfo[]>([]);
	current = $state<Conversation | null>(null);
	/** A turn is running. */
	busy = $state(false);
	/** When the model was asked, while it thinks. */
	thinkingSince = $state<number | null>(null);
	/** The answer being written now, as it streams (spec 0033). */
	streaming = $state('');
	/** The model's thinking, as it streams. */
	thinking = $state('');
	error = $state<string | null>(null);
	/** Calls waiting for „Разреши“, by id. */
	waiting = $state<Record<string, (ok: boolean) => void>>({});

	#stop = false;
	#chatId: string | null = null;
	#runningCall: string | null = null;
	#saveTimer: ReturnType<typeof setTimeout> | undefined;

	async load() {
		this.projects = await api.projects().catch(() => []);
		if (this.project && !this.projects.includes(this.project)) this.project = this.projects[0] ?? null;
		if (!this.project) this.project = this.projects[0] ?? null;
		this.list = await api.conversations().catch(() => []);
	}

	async loadModels() {
		const net = account.chosen;
		this.models = null;
		if (!net || net.public) return;
		try {
			this.models = await api.models(net.id);
			if (!this.model || !this.models.includes(this.model)) this.model = this.models[0] ?? null;
		} catch (e) {
			this.models = [];
			this.error = reason(e);
		}
	}

	async addProject(path: string) {
		try {
			const added = await api.addProject(path);
			this.projects = await api.projects();
			this.setProject(added);
		} catch (e) {
			this.error = reason(e);
		}
	}

	setProject(p: string) {
		this.project = p;
		localStorage.setItem(PROJECT, p);
		if (this.current && this.current.project !== p) this.current = null;
	}

	setMode(m: Mode) {
		this.mode = m;
		localStorage.setItem(MODE, m);
		if (this.current) {
			this.current.mode = m;
			this.save();
		}
	}

	/** Conversations of the chosen project. */
	get mine() {
		return this.list.filter((c) => c.project === this.project);
	}

	newConversation() {
		if (this.busy) return;
		this.current = null;
		this.error = null;
	}

	async open(id: string) {
		if (this.busy) return;
		try {
			this.current = await api.loadConversation<Conversation>(id);
			this.error = null;
		} catch (e) {
			this.error = reason(e);
		}
	}

	async remove(id: string) {
		await api.deleteConversation(id).catch(() => {});
		if (this.current?.id === id) this.current = null;
		this.list = this.list.filter((c) => c.id !== id);
	}

	save() {
		clearTimeout(this.#saveTimer);
		this.#saveTimer = setTimeout(() => this.saveNow(), 300);
	}

	async saveNow() {
		const c = this.current;
		if (!c) return;
		await api.saveConversation(c.id, $state.snapshot(c)).catch(() => {});
		const info: ConversationInfo = {
			id: c.id,
			title: c.title,
			project: c.project,
			network: c.network,
			updated: c.updated
		};
		this.list = [info, ...this.list.filter((x) => x.id !== c.id)];
	}

	async send(text: string) {
		const net = account.chosen;
		if (!text.trim() || this.busy || !net || !this.project || !this.model) return;
		this.error = null;
		if (!this.current) {
			const now = Date.now();
			this.current = {
				id: crypto.randomUUID(),
				title: titleOf(text),
				project: this.project,
				network: net.id,
				model: this.model,
				mode: this.mode,
				created: now,
				updated: now,
				messages: [],
				calls: {},
				turns: {},
				changes: []
			};
		}
		const conv = this.current;
		conv.model = this.model;
		conv.mode = this.mode;
		conv.messages.push({ role: 'user', content: text.trim() });
		conv.updated = Date.now();
		this.busy = true;
		this.#stop = false;
		this.save();
		try {
			const ended = await turn(
				conv,
				{
					chat: async (body) => {
						this.#chatId = crypto.randomUUID();
						this.thinkingSince = Date.now();
						this.streaming = '';
						this.thinking = '';
						try {
							return await api.chat(this.#chatId, conv.network, body, (d) => {
								if (d.content) this.streaming += d.content;
								if (d.reasoning_content) this.thinking += d.reasoning_content;
							});
						} finally {
							this.thinkingSince = null;
							this.#chatId = null;
							this.streaming = '';
							this.thinking = '';
						}
					},
					tool: async (name, args, id) => {
						this.#runningCall = id;
						try {
							return await api.tool(conv.project, name, args, id);
						} finally {
							this.#runningCall = null;
						}
					},
					approve: (call: ToolCall) =>
						new Promise<boolean>((resolve) => {
							this.waiting[call.id] = (ok) => {
								delete this.waiting[call.id];
								resolve(ok);
							};
						}),
					changed: () => this.save(),
					stopped: () => this.#stop
				},
				platform()
			);
			if (ended === 'steps')
				this.error = 'Агентът спря след 40 стъпки. Напишете „продължи“, ако искате още.';
		} catch (e) {
			const r = reason(e);
			this.error =
				r === 'stopped'
					? null
					: r.startsWith('503')
						? 'В мрежата няма устройство, което да държи модела в момента.'
						: r.startsWith('504')
							? 'Никое устройство не отговори навреме.'
							: `Моделът не отговори: ${r}`;
		} finally {
			this.busy = false;
			this.thinkingSince = null;
			for (const resolve of Object.values(this.waiting)) resolve(false);
			await this.saveNow();
		}
	}

	stop() {
		this.#stop = true;
		if (this.#chatId) api.chatCancel(this.#chatId);
		if (this.#runningCall) api.toolStop(this.#runningCall);
		for (const resolve of Object.values(this.waiting)) resolve(false);
	}

	answer(callId: string, ok: boolean) {
		this.waiting[callId]?.(ok);
	}

	/** Undoes one write of the conversation, and the later writes to the same file. */
	async undoCall(callId: string) {
		const c = this.current;
		const index = c?.calls[callId]?.change;
		if (!c || index === undefined) return;
		await this.#undo(c, undoSet(c.changes, index));
	}

	/** Undoes every write of the conversation. */
	async undoAll() {
		const c = this.current;
		if (!c) return;
		await this.#undo(
			c,
			c.changes.map((b, i) => (b.undone ? -1 : i)).filter((i) => i >= 0)
		);
	}

	async #undo(c: Conversation, indexes: number[]) {
		if (!indexes.length) return;
		try {
			const items = indexes.map((i) => {
				const { path, text } = c.changes[i];
				return { path, text };
			});
			await api.undo(c.project, items);
			for (const i of indexes) c.changes[i].undone = true;
			this.save();
		} catch (e) {
			this.error = reason(e);
		}
	}
}

export const coder = new Coder();
