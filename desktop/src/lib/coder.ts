// The coding agent's loop (spec 0032): the conversation goes to the network's model with
// the tools; the model answers with text or tool calls; the calls run here (after the
// person allows them, by the mode) and their results go back, until the model answers
// without a call, the person stops it, or 40 steps pass. No interface in here: the
// screen passes the model, the tools and the questions in (`Deps`), and coder.spec.ts
// passes scripted ones.

export type Mode = 'ask' | 'edits' | 'auto';

export interface ToolCall {
	id: string;
	type: 'function';
	function: { name: string; arguments: string };
}

export type Message =
	| { role: 'system' | 'user'; content: string }
	| { role: 'assistant'; content: string | null; tool_calls?: ToolCall[] }
	| { role: 'tool'; tool_call_id: string; content: string };

export type CallState = 'asking' | 'running' | 'done' | 'failed' | 'refused' | 'stopped';

/** What the screen shows of a tool call, beside the message. */
export interface CallView {
	state: CallState;
	/** The tool's answer as the app got it (the model gets `content` of the tool message). */
	result?: Record<string, unknown>;
	error?: string;
	millis?: number;
	/** Its write's place in `Conversation.changes`. */
	change?: number;
}

/** One answer of the model, for the screen. */
export interface TurnView {
	millis: number;
	tokensPerSecond?: number;
}

export interface Before {
	path: string;
	text: string | null;
	/** Put back already. */
	undone?: boolean;
}

export interface Conversation {
	id: string;
	title: string;
	project: string;
	network: string;
	model: string;
	mode: Mode;
	created: number;
	updated: number;
	messages: Message[];
	calls: Record<string, CallView>;
	/** By the index of the assistant message. */
	turns: Record<number, TurnView>;
	/** Every write, oldest first, for undo; never shortened, so indexes hold. */
	changes: Before[];
}

export interface Deps {
	chat(body: unknown): Promise<unknown>;
	tool(name: string, args: Record<string, unknown>, id: string): Promise<Record<string, unknown>>;
	/** Resolves true to run the call, false to refuse it. */
	approve(call: ToolCall): Promise<boolean>;
	/** Called after every change, for the screen and to save the conversation. */
	changed(): void;
	stopped(): boolean;
	now?(): number;
}

export const MAX_STEPS = 40;

const WRITES = new Set(['write_file', 'edit_file']);
const READS = new Set(['list_files', 'read_file', 'search']);

/** Whether a call waits for the person in this mode. */
export function needsApproval(name: string, mode: Mode): boolean {
	if (READS.has(name)) return false;
	if (mode === 'auto') return false;
	if (mode === 'edits') return !WRITES.has(name);
	return true;
}

export const TOOLS = [
	{
		type: 'function',
		function: {
			name: 'list_files',
			description:
				'List the files of the project (or of a folder in it), as paths relative to the project. Folders end in /. Skips .git, node_modules, target and similar.',
			parameters: {
				type: 'object',
				properties: {
					path: { type: 'string', description: 'A folder inside the project; empty for its root.' },
					depth: { type: 'integer', description: 'How many levels deep, 1-8; default 3.' }
				}
			}
		}
	},
	{
		type: 'function',
		function: {
			name: 'read_file',
			description: 'Read a text file of the project, with line numbers. For long files give a range of lines.',
			parameters: {
				type: 'object',
				properties: {
					path: { type: 'string' },
					start_line: { type: 'integer' },
					end_line: { type: 'integer' }
				},
				required: ['path']
			}
		}
	},
	{
		type: 'function',
		function: {
			name: 'write_file',
			description: 'Create a file, or replace the whole of one, with this content. Creates missing folders.',
			parameters: {
				type: 'object',
				properties: { path: { type: 'string' }, content: { type: 'string' } },
				required: ['path', 'content']
			}
		}
	},
	{
		type: 'function',
		function: {
			name: 'edit_file',
			description:
				'Replace one exact passage of a file with another. old_text must appear exactly once: copy it from read_file without the line numbers, with enough lines to be unique.',
			parameters: {
				type: 'object',
				properties: {
					path: { type: 'string' },
					old_text: { type: 'string' },
					new_text: { type: 'string' }
				},
				required: ['path', 'old_text', 'new_text']
			}
		}
	},
	{
		type: 'function',
		function: {
			name: 'search',
			description: 'Find a text (case-insensitive) in the project\'s files; answers path:line: text.',
			parameters: {
				type: 'object',
				properties: { query: { type: 'string' } },
				required: ['query']
			}
		}
	},
	{
		type: 'function',
		function: {
			name: 'run_command',
			description:
				'Run a shell command in the project\'s folder (tests, a build, a script) and get its output and exit code. No input is given to it; it is stopped after timeout_seconds (default 120).',
			parameters: {
				type: 'object',
				properties: {
					command: { type: 'string' },
					timeout_seconds: { type: 'integer' }
				},
				required: ['command']
			}
		}
	}
];

export function systemPrompt(project: string, platform: string): string {
	return [
		'You are a careful software engineer working in a project folder on the user\'s computer, through tools.',
		`The project is ${project} (${platform}). All paths are relative to it.`,
		'Look before you change: list and read the files you need. Make small, exact edits with edit_file; use write_file for new files.',
		'After a change, run the tests or the program with run_command to check it, and fix what fails.',
		'When you are done, say in a few sentences what you did and what the user should know. Answer in the language the user writes in.'
	].join('\n');
}

/** What the model gets back from a tool: short, plain text. */
export function toolText(name: string, r: Record<string, unknown>): string {
	switch (name) {
		case 'list_files': {
			const files = r.files as string[];
			return files.length ? files.join('\n') : '(empty)';
		}
		case 'read_file':
		case 'search':
			return String(r.text);
		case 'write_file':
			return `Wrote ${(r.before as Before).path}${(r.before as Before).text === null ? ' (a new file)' : ''}.`;
		case 'edit_file':
			return `Edited ${(r.before as Before).path}.`;
		case 'run_command': {
			const head = r.timed_out
				? 'Stopped: the time limit passed.'
				: r.stopped
					? 'Stopped by the user.'
					: `Exit code ${r.code}.`;
			return `${head}\n${r.output || '(no output)'}`;
		}
	}
	return JSON.stringify(r);
}

/** A conversation's title from its first request. */
export function titleOf(text: string): string {
	const t = text.trim().replace(/\s+/g, ' ');
	return t.length > 60 ? `${t.slice(0, 57)}…` : t || 'Нов разговор';
}

let seq = 0;
const callId = () => `run-${Date.now().toString(36)}-${(seq++).toString(36)}`;

interface ChatAnswer {
	choices?: { message?: { content?: string | null; tool_calls?: ToolCall[] } }[];
	timings?: { predicted_per_second?: number };
	error?: { message?: string };
}

/**
 * One turn: from the person's last message to the model's last answer. Returns how it
 * ended.
 */
export async function turn(
	conv: Conversation,
	deps: Deps,
	platform = 'macOS'
): Promise<'done' | 'stopped' | 'steps'> {
	const now = deps.now ?? Date.now;
	for (let step = 0; step < MAX_STEPS; step++) {
		if (deps.stopped()) return 'stopped';
		const started = now();
		const answer = (await deps.chat({
			model: conv.model,
			messages: [{ role: 'system', content: systemPrompt(conv.project, platform) }, ...conv.messages],
			tools: TOOLS,
			tool_choice: 'auto'
		})) as ChatAnswer;
		if (deps.stopped()) return 'stopped';
		const msg = answer.choices?.[0]?.message;
		if (!msg) throw new Error(answer.error?.message ?? 'the model answered nothing');
		const calls = (msg.tool_calls ?? []).map((c) => ({ ...c, id: c.id || callId() }));
		conv.messages.push({
			role: 'assistant',
			content: msg.content ?? null,
			...(calls.length ? { tool_calls: calls } : {})
		});
		conv.turns[conv.messages.length - 1] = {
			millis: now() - started,
			tokensPerSecond: answer.timings?.predicted_per_second
		};
		conv.updated = now();
		deps.changed();
		if (!calls.length) return 'done';

		for (const call of calls) {
			conv.calls[call.id] = { state: 'running' };
			// The stored one: a screen's reactive store keeps its own copy of what it is given.
			const view: CallView = conv.calls[call.id];
			let args: Record<string, unknown>;
			try {
				args = call.function.arguments ? JSON.parse(call.function.arguments) : {};
			} catch {
				Object.assign(view, { state: 'failed', error: 'the arguments are not JSON' });
				conv.messages.push({
					role: 'tool',
					tool_call_id: call.id,
					content: 'Error: the arguments were not valid JSON. Call the tool again.'
				});
				deps.changed();
				continue;
			}
			if (deps.stopped()) {
				view.state = 'stopped';
				conv.messages.push({ role: 'tool', tool_call_id: call.id, content: 'Stopped by the user.' });
				continue;
			}
			if (needsApproval(call.function.name, conv.mode)) {
				view.state = 'asking';
				deps.changed();
				const ok = await deps.approve(call);
				if (!ok || deps.stopped()) {
					view.state = deps.stopped() ? 'stopped' : 'refused';
					conv.messages.push({
						role: 'tool',
						tool_call_id: call.id,
						content: deps.stopped()
							? 'Stopped by the user.'
							: 'The user refused this. Do not try it again; ask what they want instead, or do something else.'
					});
					deps.changed();
					continue;
				}
				view.state = 'running';
			}
			deps.changed();
			const t0 = now();
			try {
				const r = await deps.tool(call.function.name, args, call.id);
				view.result = r;
				view.state = r.stopped ? 'stopped' : 'done';
				if (WRITES.has(call.function.name)) {
					conv.changes.push(r.before as Before);
					view.change = conv.changes.length - 1;
				}
				conv.messages.push({
					role: 'tool',
					tool_call_id: call.id,
					content: toolText(call.function.name, r)
				});
			} catch (e) {
				view.state = 'failed';
				view.error = typeof e === 'string' ? e : String(e);
				conv.messages.push({ role: 'tool', tool_call_id: call.id, content: `Error: ${view.error}` });
			}
			view.millis = now() - t0;
			conv.updated = now();
			deps.changed();
		}
	}
	return 'steps';
}

/** A line-by-line comparison of two texts, for a write's card: removed, added, kept. */
export function diff(before: string, after: string): { kind: '-' | '+' | ' '; text: string }[] {
	// A new or emptied file has no lines, and the newline that ends a file starts none.
	const lines = (t: string) => (t === '' ? [] : t.replace(/\n$/, '').split('\n'));
	const a = lines(before);
	const b = lines(after);
	// Longest common subsequence over lines; files the agent writes are small.
	if (a.length * b.length > 4_000_000)
		return [...a.map((t) => ({ kind: '-' as const, text: t })), ...b.map((t) => ({ kind: '+' as const, text: t }))];
	const dp = Array.from({ length: a.length + 1 }, () => new Uint32Array(b.length + 1));
	for (let i = a.length - 1; i >= 0; i--)
		for (let j = b.length - 1; j >= 0; j--)
			dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
	const out: { kind: '-' | '+' | ' '; text: string }[] = [];
	let i = 0;
	let j = 0;
	while (i < a.length && j < b.length) {
		if (a[i] === b[j]) {
			out.push({ kind: ' ', text: a[i] });
			i++;
			j++;
		} else if (dp[i + 1][j] >= dp[i][j + 1]) out.push({ kind: '-', text: a[i++] });
		else out.push({ kind: '+', text: b[j++] });
	}
	while (i < a.length) out.push({ kind: '-', text: a[i++] });
	while (j < b.length) out.push({ kind: '+', text: b[j++] });
	return out;
}

/**
 * What to put back to undo the write at `index`: it and the later writes to the same
 * file not undone yet, oldest first (the app restores them newest first, so the file
 * ends as it was before `index`).
 */
export function undoSet(changes: Before[], index: number): number[] {
	const path = changes[index]?.path;
	if (path === undefined || changes[index].undone) return [];
	return changes
		.map((b, i) => [b, i] as const)
		.filter(([b, i]) => i >= index && b.path === path && !b.undone)
		.map(([, i]) => i);
}
