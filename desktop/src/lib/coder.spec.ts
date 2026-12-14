import { describe, expect, it } from 'vitest';
import {
	type Conversation,
	type Deps,
	type Mode,
	diff,
	needsApproval,
	titleOf,
	turn,
	undoSet
} from './coder';

const conv = (mode: Mode = 'auto'): Conversation => ({
	id: 'c',
	title: '',
	project: '/p',
	network: 'n',
	model: 'm',
	mode,
	created: 0,
	updated: 0,
	messages: [{ role: 'user', content: 'напиши f и тест' }],
	calls: {},
	turns: {},
	changes: []
});

const call = (id: string, name: string, args: unknown) => ({
	id,
	type: 'function' as const,
	function: { name, arguments: JSON.stringify(args) }
});

/** A model that answers from a script, one answer per request. */
function scripted(answers: unknown[], over: Partial<Deps> = {}) {
	const sent: unknown[] = [];
	const ran: string[] = [];
	let stop = false;
	const deps: Deps = {
		chat: async (body) => {
			sent.push(body);
			return answers.shift();
		},
		tool: async (name, args) => {
			ran.push(name);
			if (name === 'write_file') return { before: { path: args.path, text: null } };
			if (name === 'run_command') return { code: 0, output: '1 passed', timed_out: false, stopped: false };
			return { files: ['f.py'] };
		},
		approve: async () => true,
		changed: () => {},
		stopped: () => stop,
		...over
	};
	return { deps, sent, ran, stop: () => (stop = true) };
}

const say = (content: string) => ({ choices: [{ message: { content } }] });
const use = (...calls: ReturnType<typeof call>[]) => ({
	choices: [{ message: { content: null, tool_calls: calls } }],
	timings: { predicted_per_second: 12.5 }
});

describe('turn', () => {
	it('runs the calls and sends their results back until the model answers', async () => {
		const c = conv();
		const s = scripted([
			use(call('a', 'write_file', { path: 'f.py', content: 'def f(): pass' })),
			use(call('b', 'run_command', { command: 'pytest' })),
			say('Готово.')
		]);
		expect(await turn(c, s.deps)).toBe('done');
		expect(s.ran).toEqual(['write_file', 'run_command']);
		expect(c.changes).toEqual([{ path: 'f.py', text: null }]);
		expect(c.calls.a.change).toBe(0);
		expect(c.calls.b.state).toBe('done');
		const roles = c.messages.map((m) => m.role);
		expect(roles).toEqual(['user', 'assistant', 'tool', 'assistant', 'tool', 'assistant']);
		expect(c.messages[4]).toMatchObject({ content: 'Exit code 0.\n1 passed' });
		expect(c.turns[1].tokensPerSecond).toBe(12.5);
		// The tools and a system prompt go with every request.
		expect((s.sent[2] as { messages: { role: string }[] }).messages[0].role).toBe('system');
		expect((s.sent[0] as { tools: unknown[] }).tools).toHaveLength(6);
	});

	it('in ask mode runs nothing the person refuses, and tells the model', async () => {
		const c = conv('ask');
		const asked: string[] = [];
		const s = scripted(
			[use(call('a', 'list_files', {}), call('b', 'write_file', { path: 'x', content: '' })), say('Добре.')],
			{ approve: async (k) => (asked.push(k.function.name), false) }
		);
		await turn(c, s.deps);
		expect(asked).toEqual(['write_file']);
		expect(s.ran).toEqual(['list_files']);
		expect(c.calls.b.state).toBe('refused');
		expect(c.changes).toEqual([]);
		expect((c.messages[3] as { content: string }).content).toContain('refused');
	});

	it('stops between steps', async () => {
		const c = conv();
		const s = scripted([use(call('a', 'run_command', { command: 'make' })), say('never')]);
		s.deps.tool = async () => {
			s.stop();
			return { code: null, output: '', timed_out: false, stopped: true };
		};
		expect(await turn(c, s.deps)).toBe('stopped');
		expect(c.calls.a.state).toBe('stopped');
	});

	it('answers bad arguments and failing tools with an error, and goes on', async () => {
		const c = conv();
		const s = scripted([
			{ choices: [{ message: { content: null, tool_calls: [{ id: 'a', type: 'function', function: { name: 'read_file', arguments: '{oops' } }] } }] },
			use(call('b', 'read_file', { path: '../x' })),
			say('Не мога.')
		]);
		s.deps.tool = async () => Promise.reject('../x: only paths inside the project');
		expect(await turn(c, s.deps)).toBe('done');
		expect(c.calls.a.state).toBe('failed');
		expect(c.calls.b.error).toContain('inside the project');
	});

	it('gives up after the step limit', async () => {
		const answers = Array.from({ length: 50 }, (_, i) => use(call(`c${i}`, 'list_files', {})));
		expect(await turn(conv(), scripted(answers).deps)).toBe('steps');
	});
});

describe('the rest', () => {
	it('asks by mode', () => {
		expect(needsApproval('read_file', 'ask')).toBe(false);
		expect(needsApproval('write_file', 'ask')).toBe(true);
		expect(needsApproval('write_file', 'edits')).toBe(false);
		expect(needsApproval('run_command', 'edits')).toBe(true);
		expect(needsApproval('run_command', 'auto')).toBe(false);
	});

	it('shows a new file as added lines only', () => {
		expect(diff('', 'a\n\nb\n')).toEqual([
			{ kind: '+', text: 'a' },
			{ kind: '+', text: '' },
			{ kind: '+', text: 'b' }
		]);
	});

	it('compares lines', () => {
		expect(diff('a\nb\nc', 'a\nB\nc')).toEqual([
			{ kind: ' ', text: 'a' },
			{ kind: '-', text: 'b' },
			{ kind: '+', text: 'B' },
			{ kind: ' ', text: 'c' }
		]);
	});

	it('undoes a write with the later writes to its file', () => {
		const changes = [
			{ path: 'a', text: null },
			{ path: 'b', text: 'x' },
			{ path: 'a', text: '1' },
			{ path: 'a', text: '2', undone: true }
		];
		expect(undoSet(changes, 0)).toEqual([0, 2]);
		expect(undoSet(changes, 2)).toEqual([2]);
		expect(undoSet(changes, 3)).toEqual([]);
	});

	it('titles a conversation by its first request', () => {
		expect(titleOf('  напиши   тест ')).toBe('напиши тест');
		expect(titleOf('x'.repeat(80))).toHaveLength(58);
	});
});
