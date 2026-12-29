import { describe, expect, it } from 'vitest';
import type { DeviceView } from '#lib/protocol/DeviceView.ts';
import {
	expectedCount,
	inOrder,
	installCommand,
	nameIsEnough,
	roomState,
	roomText
} from './room.ts';

const computer = (over: Partial<DeviceView> = {}): DeviceView => ({
	id: crypto.randomUUID(),
	name: 'PC1',
	number: null,
	status: 'active',
	paused: false,
	backend: 'native',
	vendor: 'cpu',
	architecture: 'x86_64',
	units_done: 5,
	online: true,
	first_seen_at: 0,
	last_seen_at: 0,
	client_version: 'swarm-agent-0.1.2',
	resting: false,
	blocked: false,
	...over
});

describe('a computer room', () => {
	it('names what each computer needs', () => {
		const state = (over: Partial<DeviceView>) => roomState(computer(over), '0.1.2');
		expect(state({})).toBe('fine');
		expect(state({ status: 'pending', units_done: 0 })).toBe('waiting');
		expect(state({ online: false })).toBe('gone');
		expect(state({ online: false, resting: true })).toBe('resting');
		expect(state({ online: false, blocked: true })).toBe('blocked');
		expect(state({ paused: true })).toBe('paused');
		expect(state({ units_done: 0 })).toBe('fresh');
		expect(state({ client_version: 'swarm-agent-0.1.1' })).toBe('old');
		// Everything but a computer that works says what to do.
		for (const s of ['waiting', 'blocked', 'gone', 'paused', 'old', 'fresh', 'resting'] as const)
			expect(roomText(s).help).toBeTruthy();
		expect(roomText('fine').help).toBeNull();
	});

	it('calls a version old by its numbers, and only when it is known', () => {
		const old = (version: string | null, latest: string | null) =>
			roomState(computer({ client_version: version }), latest) === 'old';
		expect(old('swarm-agent-0.9.0', '0.10.0')).toBe(true);
		expect(old('swarm-agent-0.10.0', '0.9.9')).toBe(false);
		expect(old('swarm-agent-1.0.0', '0.9.9')).toBe(false);
		expect(old(null, '0.9.9')).toBe(false);
		expect(old('swarm-agent-0.1.0', null)).toBe(false);
	});

	it('lists what needs somebody first, then by name, without phones', () => {
		const list = inOrder(
			[
				computer({ name: 'PC10' }),
				computer({ name: 'PC2' }),
				computer({ name: 'PC7', online: false }),
				computer({ name: 'Телефон', backend: 'webgpu' }),
				computer({ name: 'PC9', status: 'pending' })
			],
			null
		);
		expect(list.map((c) => c.device.name)).toEqual(['PC9', 'PC7', 'PC2', 'PC10']);
	});

	it('tells the installer the address only where it is not the built-in one', () => {
		expect(nameIsEnough('swarmrelay.duckdns.org')).toBe(true);
		expect(installCommand('7kq2m9xwpa', 'swarmrelay.duckdns.org')).toBe(
			'msiexec /i "Royak-7kq2m9xwpa.msi" /qn'
		);
		expect(installCommand('7kq2m9xwpa', 'royak.example')).toBe(
			'msiexec /i "Royak-7kq2m9xwpa.msi" OPTIONS="--url wss://royak.example/ws/worker" /qn'
		);
	});

	it('takes a whole number of computers', () => {
		expect(expectedCount(' 20 ')).toBe(20);
		for (const no of ['', '0', '-3', '2.5', 'двайсет', '99999'])
			expect(expectedCount(no)).toBeNull();
	});
});
