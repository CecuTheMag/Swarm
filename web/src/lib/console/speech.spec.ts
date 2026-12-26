import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiFailure } from '#lib/api.ts';
import { clock, sendPiece, transcriptSrt, transcriptText } from './speech.ts';

const said = [
	{ chunk: { start_ms: 0, ms: 21_500 }, text: ' Добро утро. ' },
	{ chunk: { start_ms: 21_500, ms: 20_000 }, text: null },
	{ chunk: { start_ms: 3_725_040, ms: 1_000 }, text: 'Край.' }
];

describe('a transcript', () => {
	it('names moments as people do', () => {
		expect([0, 63_000, 3_725_040].map(clock)).toEqual(['0:00', '1:03', '1:02:05']);
	});
	it('is saved as text, a gap where nothing is known yet', () => {
		expect(transcriptText(said)).toBe('Добро утро.\n[…]\nКрай.\n');
	});
	it('is saved as subtitles', () => {
		expect(transcriptSrt(said)).toBe(
			'1\n00:00:00,000 --> 00:00:21,500\nДобро утро.\n\n2\n01:02:05,040 --> 01:02:06,040\nКрай.\n'
		);
	});
});

describe('sending a piece', () => {
	afterEach(() => vi.unstubAllGlobals());
	const answers = (...list: (Response | Error)[]) => {
		const calls = vi.fn(async () => {
			const next = list.shift()!;
			if (next instanceof Error) throw next;
			return next;
		});
		vi.stubGlobal('fetch', calls);
		return calls;
	};
	const kept = () => Response.json({ sha256: 'ab', ms: 20 });

	it('is tried again after a lost connection and a server that is restarting', async () => {
		const calls = answers(
			new TypeError('Failed to fetch'),
			new Response('<html>502</html>', { status: 502 }),
			kept()
		);
		expect(await sendPiece('n', 'x', [0, 0])).toEqual({ sha256: 'ab', ms: 20 });
		expect(calls).toHaveBeenCalledTimes(3);
	});

	it('gives up in the end, and at once when the server refuses it', async () => {
		answers(new TypeError('offline'), new TypeError('offline'));
		await expect(sendPiece('n', 'x', [0])).rejects.toMatchObject({ status: 0 });
		const calls = answers(Response.json({ error: 'no' }, { status: 400 }), kept());
		await expect(sendPiece('n', 'x', [0, 0])).rejects.toBeInstanceOf(ApiFailure);
		expect(calls).toHaveBeenCalledTimes(1);
	});
});
