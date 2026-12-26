// Speech jobs in the console (spec 0036): a recording cut and uploaded, and its
// transcript as text or subtitles.
import { cut, encodeUlaw, SAMPLE_RATE } from '#lib/speech.ts';
import type { AsrChunk } from '#lib/protocol/AsrChunk.ts';

export const LANGUAGE_TEXT: Record<string, string> = {
	bg: 'български',
	en: 'английски',
	de: 'немски',
	fr: 'френски',
	es: 'испански',
	ru: 'руски'
};

const AT_ONCE = 4;

/** Uploads the recording's pieces, a few at a time; `done` is told the share sent. */
export async function uploadRecording(
	networkId: string,
	samples: Float32Array,
	done: (share: number) => void
): Promise<AsrChunk[]> {
	const pieces = cut(samples);
	const chunks: AsrChunk[] = new Array(pieces.length);
	let next = 0;
	let sent = 0;
	const send = async () => {
		while (next < pieces.length) {
			const i = next++;
			const { start, end } = pieces[i];
			const res = await fetch(`/api/networks/${networkId}/recordings`, {
				method: 'POST',
				credentials: 'same-origin',
				headers: { 'content-type': 'application/octet-stream' },
				body: encodeUlaw(samples.subarray(start, end))
			});
			const reply = (await res.json()) as { sha256: string; ms: number; error?: string };
			if (!res.ok) throw new Error(reply.error ?? `HTTP ${res.status}`);
			const start_ms = Math.round((start / SAMPLE_RATE) * 1000);
			chunks[i] = { sha256: reply.sha256, start_ms, ms: Math.max(1, reply.ms) };
			done(++sent / pieces.length);
		}
	};
	await Promise.all(Array.from({ length: AT_ONCE }, send));
	return chunks;
}

/** `1:02:03`, or `2:03` under an hour. */
export function clock(ms: number): string {
	const s = Math.floor(ms / 1000);
	const two = (n: number) => String(n).padStart(2, '0');
	const h = Math.floor(s / 3600);
	const rest = `${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
	return h > 0 ? `${h}:${rest}` : `${Math.floor(s / 60)}:${two(s % 60)}`;
}

type Said = { chunk: Pick<AsrChunk, 'start_ms' | 'ms'>; text: string | null };

export function transcriptText(said: Said[]): string {
	return said.map((s) => (s.text ?? '[…]').trim()).join('\n') + '\n';
}

/** The transcript as subtitles (SubRip), one for each piece. */
export function transcriptSrt(said: Said[]): string {
	const at = (ms: number) => {
		const pad = (n: number, w: number) => String(n).padStart(w, '0');
		const s = Math.floor(ms / 1000);
		return `${pad(Math.floor(s / 3600), 2)}:${pad(Math.floor(s / 60) % 60, 2)}:${pad(s % 60, 2)},${pad(ms % 1000, 3)}`;
	};
	return said
		.filter((s) => s.text?.trim())
		.map(
			({ chunk: c, text }, i) =>
				`${i + 1}\n${at(c.start_ms)} --> ${at(c.start_ms + c.ms)}\n${text!.trim()}\n`
		)
		.join('\n');
}
