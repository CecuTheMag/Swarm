import { describe, expect, it } from 'vitest';
import { base64url, deviceKey, normalHost, proofMessage } from './device-key.ts';

describe('device key', () => {
	it('compares hosts and builds the proof as the coordinator does', () => {
		expect(normalHost('Swarm.Example:443')).toBe('swarm.example');
		expect(normalHost('a.example:80')).toBe('a.example');
		expect(normalHost('127.0.0.1:7700')).toBe('127.0.0.1:7700');
		// The same vector as protocol's device_ids_and_proofs test.
		expect(new TextDecoder().decode(proofMessage('A.example:443', 'bm9uY2U'))).toBe(
			'swarm-device-proof-v1\na.example\nbm9uY2U'
		);
		expect(base64url(new Uint8Array([0xfb, 0xff, 0xfe]))).toBe('-__-');
	});

	it('makes a P-256 key whose signatures are r‖s', async () => {
		const key = (await deviceKey())!;
		expect(key.publicKey.length).toBe(65);
		expect((await key.sign(new Uint8Array([1, 2, 3]))).length).toBe(64);
	});
});
