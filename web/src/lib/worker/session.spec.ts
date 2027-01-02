import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CoordinatorMessage } from '#lib/protocol/CoordinatorMessage.ts';
import type { WorkerMessage } from '#lib/protocol/WorkerMessage.ts';

// The session against a scripted coordinator and a compute engine whose units finish
// when the test says so: connection losses can be placed exactly where real networks
// put them only sometimes.

const runs: { lease: string; resolve: () => void }[] = [];

/** The engines made so far: what each was asked to run on, and how to take its GPU away. */
const engines: { backend?: string; lose: () => void; terminated: boolean }[] = [];
/** Whether the browser has a GPU to give. */
let gpu = false;

vi.mock('./compute-client.ts', () => ({
	ComputeClient: class {
		private engine: (typeof engines)[number];
		private rejects: ((e: Error) => void)[] = [];
		constructor(onDeviceLost: (reason: string) => void) {
			this.engine = { lose: () => onDeviceLost('test'), terminated: false };
			engines.push(this.engine);
		}
		init = async (backend?: string) => {
			this.engine.backend = backend;
			return gpu && backend !== 'wasm'
				? { backend: 'webgpu', vendor: 'amd', architecture: 'test' }
				: { backend: 'wasm', vendor: 'cpu', architecture: 'test' };
		};
		run = (_template: unknown, params: { lease: string }) =>
			new Promise((resolve, reject) => {
				this.rejects.push(reject);
				runs.push({
					lease: params.lease,
					resolve: () => resolve({ output: { inside: 1 }, elapsed_ms: 100 })
				});
			});
		abort() {}
		terminate() {
			this.engine.terminated = true;
			for (const reject of this.rejects) reject(new Error('compute worker terminated'));
		}
	}
}));

class FakeSocket {
	static OPEN = 1;
	static all: FakeSocket[] = [];
	readyState = FakeSocket.OPEN;
	sent: WorkerMessage[] = [];
	onopen: (() => void) | null = null;
	onmessage: ((e: { data: string }) => void) | null = null;
	onclose: (() => void) | null = null;
	constructor(readonly url: string) {
		FakeSocket.all.push(this);
	}
	send(text: string) {
		this.sent.push(JSON.parse(text) as WorkerMessage);
	}
	close() {
		this.readyState = 3;
	}
	/** A message from the coordinator. */
	receive(msg: CoordinatorMessage) {
		this.onmessage?.({ data: JSON.stringify(msg) });
	}
	/** The network drops the connection. */
	drop() {
		this.readyState = 3;
		this.onclose?.();
	}
	requests() {
		return this.sent.filter((m) => m.type === 'request_work').length;
	}
}

const { WorkerSession } = await import('./session.svelte.ts');

const assign = (lease: string): CoordinatorMessage => ({
	type: 'assign',
	lease_id: lease,
	unit_id: lease,
	template: { id: 'pi', version: 1, sha256: '' },
	params: { lease },
	lease_expires_at: 0
});

/** Connects the latest socket as the coordinator would. */
function welcome(ws: FakeSocket) {
	ws.onopen?.();
	ws.receive({ type: 'welcome', worker_id: 'w', heartbeat_interval_ms: 10_000 });
}

beforeEach(() => {
	vi.useFakeTimers();
	vi.stubGlobal('WebSocket', FakeSocket);
	runs.length = 0;
	engines.length = 0;
	gpu = false;
	FakeSocket.all = [];
});

afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

describe('WorkerSession', () => {
	it('proves its device key: the hello carries it, the proof verifies against it', async () => {
		vi.useRealTimers();
		const session = new WorkerSession('wss://Swarm.Example:443/ws/worker');
		await session.start();
		const ws = FakeSocket.all[0];
		ws.onopen?.();
		const hello = ws.sent[0] as Extract<WorkerMessage, { type: 'hello' }>;
		expect(hello.type).toBe('hello');
		const raw = Uint8Array.from(atob(hello.key!.replace(/-/g, '+').replace(/_/g, '/')), (c) =>
			c.charCodeAt(0)
		);
		expect(raw.length).toBe(65);
		expect(raw[0]).toBe(4);
		// No storage here: no id from before keys, and none made up.
		expect(hello.client_id).toBeUndefined();

		ws.receive({ type: 'challenge', nonce: 'bm9uY2U' });
		await vi.waitFor(() => expect(ws.sent.some((m) => m.type === 'proof')).toBe(true));
		const proof = ws.sent.find((m) => m.type === 'proof') as Extract<
			WorkerMessage,
			{ type: 'proof' }
		>;
		const signature = Uint8Array.from(
			atob(proof.signature.replace(/-/g, '+').replace(/_/g, '/')),
			(c) => c.charCodeAt(0)
		);
		expect(signature.length).toBe(64);
		const key = await crypto.subtle.importKey(
			'raw',
			raw,
			{ name: 'ECDSA', namedCurve: 'P-256' },
			false,
			['verify']
		);
		// Signed for the host as the coordinator compares it: no default port, lower case.
		const message = new TextEncoder().encode('swarm-device-proof-v1\nswarm.example\nbm9uY2U');
		expect(
			await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, key, signature, message)
		).toBe(true);
		session.stop();
	});

	it('computes the units of a new connection although the old unit was still running', async () => {
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		const first = FakeSocket.all[0];
		welcome(first);
		expect(first.requests()).toBe(2);
		first.receive(assign('a'));
		first.receive(assign('b'));
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a']));

		// Signal lost while unit a computes; the page reconnects after its back-off and
		// gets new units before a is done.
		first.drop();
		await vi.advanceTimersByTimeAsync(1000);
		const second = FakeSocket.all[1];
		expect(second).toBeDefined();
		welcome(second);
		second.receive(assign('c'));
		second.receive(assign('d'));

		// a finishes: its result belongs to the lost connection and is dropped; c is next.
		runs[0].resolve();
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a', 'c']));
		expect(second.sent.some((m) => m.type === 'result' && m.lease_id === 'a')).toBe(false);

		runs[1].resolve();
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a', 'c', 'd']));
		expect(second.sent.filter((m) => m.type === 'result').map((m) => m.lease_id)).toEqual(['c']);
		session.destroy();
	});

	it('drops units the coordinator calls off, started or not, and asks for the next ones', async () => {
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		const ws = FakeSocket.all[0];
		welcome(ws);
		// It says it understands `cancel` (spec 0029).
		expect(ws.sent[0]).toMatchObject({ type: 'hello', cancels: true });
		ws.receive(assign('a'));
		ws.receive(assign('b'));
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a']));
		const asked = ws.requests();

		// b waits in the queue: it leaves it, and its place is asked for.
		ws.receive({ type: 'cancel', lease_id: 'b' });
		expect(ws.requests()).toBe(asked + 1);
		// a computes: no more heartbeats for it, and its result is never sent.
		ws.receive({ type: 'cancel', lease_id: 'a' });
		expect(ws.requests()).toBe(asked + 2);
		expect(session.unitsCancelled).toBe(2);
		ws.receive(assign('c'));
		await vi.advanceTimersByTimeAsync(10_000);
		const beat = ws.sent.findLast((m) => m.type === 'heartbeat') as Extract<
			WorkerMessage,
			{ type: 'heartbeat' }
		>;
		expect(beat.lease_ids).toEqual(['c']);
		runs[0].resolve();
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a', 'c']));
		runs[1].resolve();
		await vi.waitFor(() =>
			expect(ws.sent.filter((m) => m.type === 'result').map((m) => m.lease_id)).toEqual(['c'])
		);

		// A result already sent is acknowledged as usual: the cancel changes nothing.
		const before = ws.requests();
		ws.receive({ type: 'cancel', lease_id: 'c' });
		expect(ws.requests()).toBe(before);
		expect(session.unitsCancelled).toBe(2);
		session.destroy();
	});

	it('does not take a cancel for an answer the coordinator owes', async () => {
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		const ws = FakeSocket.all[0];
		welcome(ws);
		ws.receive(assign('a'));
		await vi.waitFor(() => expect(runs.length).toBe(1));
		// Requests are still owed an answer: a cancel does not count as one, so a
		// coordinator that stops answering is still noticed.
		ws.receive({ type: 'cancel', lease_id: 'a' });
		await vi.advanceTimersByTimeAsync(60_000);
		expect(FakeSocket.all.length).toBeGreaterThan(1);
		session.destroy();
	});

	it('tells the coordinator whether the device runs community programs', async () => {
		const hello = async (community: boolean) => {
			const session = new WorkerSession('ws://test/ws/worker', undefined, 'ABCD-EFGH');
			session.community = community;
			await session.start();
			const ws = FakeSocket.all.at(-1)!;
			ws.onopen?.();
			session.destroy();
			return ws.sent.find((m) => m.type === 'hello');
		};
		// Allowed is the default, so it is left out; refusing is said.
		expect(await hello(true)).not.toHaveProperty('community');
		expect(await hello(false)).toMatchObject({ community: false, join_code: 'ABCD-EFGH' });
	});

	it('reconnects with growing back-off while the coordinator is unreachable', async () => {
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		FakeSocket.all[0].drop();
		expect(session.status).toBe('reconnecting');
		for (const delay of [1000, 2000, 4000]) {
			const before = FakeSocket.all.length;
			await vi.advanceTimersByTimeAsync(delay - 1);
			expect(FakeSocket.all.length).toBe(before);
			await vi.advanceTimersByTimeAsync(1);
			expect(FakeSocket.all.length).toBe(before + 1);
			FakeSocket.all.at(-1)!.drop();
		}
		// Once connected again, the back-off starts over.
		await vi.advanceTimersByTimeAsync(8000);
		welcome(FakeSocket.all.at(-1)!);
		FakeSocket.all.at(-1)!.drop();
		const before = FakeSocket.all.length;
		await vi.advanceTimersByTimeAsync(1000);
		expect(FakeSocket.all.length).toBe(before + 1);
		session.destroy();
	});

	it('a lost GPU gives its units back and computes again by itself', async () => {
		gpu = true;
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		const first = FakeSocket.all[0];
		welcome(first);
		first.receive(assign('a'));
		await vi.waitFor(() => expect(runs.length).toBe(1));

		engines[0].lose();
		expect(session.status).toBe('recovering');
		expect(first.readyState).toBe(3);
		expect(engines[0].terminated).toBe(true);
		// A pause that ends meanwhile does not connect a device that cannot compute.
		session.setPause('hidden');
		session.setPause(null);
		expect(session.status).toBe('recovering');
		await vi.advanceTimersByTimeAsync(9_999);
		expect(FakeSocket.all.length).toBe(1);
		await vi.advanceTimersByTimeAsync(1);
		expect(FakeSocket.all.length).toBe(2);
		const second = FakeSocket.all[1];
		welcome(second);
		second.receive(assign('b'));
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a', 'b']));
		runs[1].resolve();
		await vi.waitFor(() => expect(second.sent.some((m) => m.type === 'result')).toBe(true));
		// Nothing is said about the unit that went back with the first connection.
		expect(second.sent.some((m) => m.type === 'failed')).toBe(false);
		session.destroy();
	});

	it('a GPU lost again and again leaves the device on its CPU until the next start', async () => {
		gpu = true;
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		engines[0].lose();
		// The browser has none to give at the first try; it is lost again after the second.
		gpu = false;
		await vi.advanceTimersByTimeAsync(10_000);
		expect(session.status).toBe('recovering');
		gpu = true;
		await vi.advanceTimersByTimeAsync(60_000);
		expect(session.device?.backend).toBe('webgpu');
		expect(session.status).toBe('connecting');
		engines.at(-1)!.lose();
		await vi.advanceTimersByTimeAsync(300_000);
		expect(session.device?.backend).toBe('webgpu');
		engines.at(-1)!.lose();
		await vi.advanceTimersByTimeAsync(0);
		expect(engines.at(-1)!.backend).toBe('wasm');
		expect(session.device?.backend).toBe('wasm');
		expect(session.status).toBe('connecting');

		session.stop();
		await session.start();
		expect(session.device?.backend).toBe('webgpu');
		// Half an hour of calm starts the count over.
		engines.at(-1)!.lose();
		await vi.advanceTimersByTimeAsync(10_000 + 31 * 60_000);
		engines.at(-1)!.lose();
		const before = engines.length;
		await vi.advanceTimersByTimeAsync(10_000);
		expect(engines.length).toBe(before + 1);
		session.destroy();
	});

	it('stopping while the GPU is away stays stopped', async () => {
		gpu = true;
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		engines[0].lose();
		session.stop();
		await vi.advanceTimersByTimeAsync(600_000);
		expect(session.status).toBe('stopped');
		expect(engines.length).toBe(1);
		session.destroy();
	});

	it('treats a connection that stops answering as lost', async () => {
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		const first = FakeSocket.all[0];
		welcome(first);
		// Two work requests go unanswered: a half-open connection, as after a phone
		// switches networks.
		await vi.advanceTimersByTimeAsync(20_000);
		expect(session.status).toBe('reconnecting');
		await vi.advanceTimersByTimeAsync(1000);
		expect(FakeSocket.all.length).toBe(2);
		session.destroy();
	});

	it('pausing finishes the unit in hand, then disconnects without reconnecting', async () => {
		const session = new WorkerSession('ws://test/ws/worker');
		session.power = 100;
		await session.start();
		const ws = FakeSocket.all[0];
		welcome(ws);
		ws.receive(assign('a'));
		ws.receive(assign('b'));
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a']));

		session.setPause('hidden');
		runs[0].resolve();
		await vi.waitFor(() =>
			expect(ws.sent.filter((m) => m.type === 'result').map((m) => m.lease_id)).toEqual(['a'])
		);
		// b, fetched in advance, is not started: it goes back to the queue on disconnect.
		expect(runs.map((r) => r.lease)).toEqual(['a']);
		expect(ws.readyState).toBe(FakeSocket.OPEN);
		ws.receive({ type: 'ack', lease_id: 'a', accepted: true });
		expect(ws.readyState).toBe(3);
		expect(session.status).toBe('paused');
		expect(session.unitsAccepted).toBe(1);
		await vi.advanceTimersByTimeAsync(60_000);
		expect(FakeSocket.all.length).toBe(1);

		// Back to the page: a new connection.
		session.setPause(null);
		expect(FakeSocket.all.length).toBe(2);
		welcome(FakeSocket.all[1]);
		expect(FakeSocket.all[1].requests()).toBeGreaterThan(0);
		session.destroy();
	});

	it('pausing while idle disconnects once owed answers arrive, or after a timeout', async () => {
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		const ws = FakeSocket.all[0];
		welcome(ws);
		session.setPause('battery');
		// Two work requests are still unanswered.
		expect(ws.readyState).toBe(FakeSocket.OPEN);
		await vi.advanceTimersByTimeAsync(3000);
		expect(ws.readyState).toBe(3);
		expect(session.status).toBe('paused');
		session.destroy();
	});

	it('a device that resumes before it disconnected keeps its connection', async () => {
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		const ws = FakeSocket.all[0];
		welcome(ws);
		session.setPause('hidden');
		session.setPause(null);
		ws.receive(assign('a'));
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a']));
		await vi.advanceTimersByTimeAsync(5000);
		expect(ws.readyState).toBe(FakeSocket.OPEN);
		expect(FakeSocket.all.length).toBe(1);
		session.destroy();
	});

	it('a CPU device trains one network per thread at once, other units alone', async () => {
		vi.stubGlobal('navigator', { hardwareConcurrency: 4 });
		const session = new WorkerSession('ws://test/ws/worker');
		await session.start();
		const ws = FakeSocket.all[0];
		welcome(ws);
		const nn = (lease: string): CoordinatorMessage => ({
			...(assign(lease) as Extract<CoordinatorMessage, { type: 'assign' }>),
			template: { id: 'nn', version: 1, sha256: '' }
		});
		ws.receive(nn('a'));
		// Three lanes (all threads but one) and one unit in advance: four held.
		expect(ws.requests()).toBe(4);
		ws.receive(nn('b'));
		ws.receive(nn('c'));
		ws.receive(nn('d'));
		ws.receive(assign('pi'));
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a', 'b', 'c']));

		// A thread frees up: the next network starts; the π unit waits for all of them.
		runs[1].resolve();
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a', 'b', 'c', 'd']));
		runs[0].resolve();
		runs[2].resolve();
		await vi.advanceTimersByTimeAsync(0);
		expect(runs).toHaveLength(4);
		runs[3].resolve();
		await vi.waitFor(() => expect(runs.map((r) => r.lease).at(-1)).toBe('pi'));
		expect(ws.sent.filter((m) => m.type === 'result').map((m) => m.lease_id)).toEqual([
			'b',
			'a',
			'c',
			'd'
		]);
		session.destroy();
	});

	it('rests between units at reduced power', async () => {
		const session = new WorkerSession('ws://test/ws/worker');
		session.power = 50;
		await session.start();
		const ws = FakeSocket.all[0];
		welcome(ws);
		ws.receive(assign('a'));
		ws.receive(assign('b'));
		await vi.waitFor(() => expect(runs.map((r) => r.lease)).toEqual(['a']));
		// a took 100 ms; at 50 % the device rests 100 ms before b.
		runs[0].resolve();
		await vi.advanceTimersByTimeAsync(99);
		expect(runs.map((r) => r.lease)).toEqual(['a']);
		await vi.advanceTimersByTimeAsync(1);
		expect(runs.map((r) => r.lease)).toEqual(['a', 'b']);
		session.destroy();
	});

	it('a pause cuts a rest short', async () => {
		const session = new WorkerSession('ws://test/ws/worker');
		session.power = 25;
		await session.start();
		const ws = FakeSocket.all[0];
		welcome(ws);
		ws.receive(assign('a'));
		await vi.waitFor(() => expect(runs.length).toBe(1));
		runs[0].resolve();
		await vi.advanceTimersByTimeAsync(10);
		ws.receive({ type: 'ack', lease_id: 'a', accepted: true });
		ws.receive({ type: 'no_work', retry_after_ms: 5000 });
		ws.receive({ type: 'no_work', retry_after_ms: 5000 });
		// Resting 300 ms after a; the pause does not wait for it.
		session.setPause('hidden');
		await vi.advanceTimersByTimeAsync(0);
		expect(ws.readyState).toBe(3);
		session.destroy();
	});

	it('joins the network of its link and obeys its owner (spec 0010)', async () => {
		const session = new WorkerSession('ws://test/ws/worker', undefined, 'lab12code');
		await session.start();
		const ws = FakeSocket.all[0];
		welcome(ws);
		expect(ws.sent[0]).toMatchObject({ type: 'hello', join_code: 'lab12code' });
		const asked = ws.requests();
		expect(asked).toBeGreaterThan(0);

		// Paused by the owner: no more requests, and a control message is no answer to
		// one (owed replies still time out as before).
		ws.receive({ type: 'control', control: { state: 'paused_by_owner' }, max_power: 100 });
		for (let i = 0; i < asked; i++) ws.receive({ type: 'no_work', retry_after_ms: 100 });
		await vi.advanceTimersByTimeAsync(5_000);
		expect(ws.requests()).toBe(asked);
		expect(session.status).toBe('held');
		expect(ws.readyState).toBe(FakeSocket.OPEN);

		// Running again: it asks for work at once, within the network's power limit.
		ws.receive({ type: 'control', control: { state: 'running' }, max_power: 50 });
		expect(ws.requests()).toBeGreaterThan(asked);
		session.power = 100;
		expect(session.effectivePower).toBe(50);
		session.destroy();
	});

	it('a removed device stops instead of reconnecting', async () => {
		const session = new WorkerSession('ws://test/ws/worker', undefined, 'lab12code');
		await session.start();
		const ws = FakeSocket.all[0];
		welcome(ws);
		ws.receive({ type: 'control', control: { state: 'removed' }, max_power: 100 });
		ws.receive({ type: 'error', message: 'this device was removed from the network' });
		ws.drop();
		await vi.advanceTimersByTimeAsync(30_000);
		expect(session.status).toBe('stopped');
		expect(FakeSocket.all.length).toBe(1);
		session.destroy();
	});
});
