// Correcting a transcript (spec 0060): the same mistake put right everywhere, and the sound
// of a part, heard from the person's own file. The server deleted its copy.
import { cut, SAMPLE_RATE } from '#lib/speech.ts';
import type { AsrChunk } from '#lib/protocol/AsrChunk.ts';

const LETTER = '[\\p{L}\\p{N}]';
const quote = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
/** `phrase` where it stands as whole words, whatever its case. */
const whole = (phrase: string) =>
	new RegExp(`(?<!${LETTER})${quote(phrase).replace(/\s+/g, '\\s+')}(?!${LETTER})`, 'giu');

export const countOf = (text: string, phrase: string) => text.match(whole(phrase))?.length ?? 0;

/** `text` with `right` for each `wrong`; a capital at the start of a sentence stays one. */
export function putRight(text: string, wrong: string, right: string): string {
	const small = wrong[0] === wrong[0].toLowerCase();
	return text.replace(whole(wrong), (found) =>
		small && found[0] !== found[0].toLowerCase() ? right[0].toUpperCase() + right.slice(1) : right
	);
}

/** The most words a mistake worth looking for elsewhere has. */
const MOST_WORDS = 4;

/**
 * What a correction changed, when it is one place of a few words: a name heard wrong once is
 * mostly heard wrong everywhere.
 */
export function mistakeIn(before: string, after: string): { wrong: string; right: string } | null {
	const words = (t: string) => t.match(/[\p{L}\p{N}]+(?:[-’'][\p{L}\p{N}]+)*/gu) ?? [];
	const [a, b] = [words(before), words(after)];
	let start = 0;
	while (start < a.length && start < b.length && a[start] === b[start]) start++;
	let end = 0;
	while (
		end < a.length - start &&
		end < b.length - start &&
		a[a.length - 1 - end] === b[b.length - 1 - end]
	)
		end++;
	const wrong = a.slice(start, a.length - end);
	const right = b.slice(start, b.length - end);
	if (wrong.length === 0 || right.length === 0) return null;
	if (wrong.length > MOST_WORDS || right.length > MOST_WORDS) return null;
	// A short word („на“) is right elsewhere.
	if (wrong.join('').length < 4) return null;
	return { wrong: wrong.join(' '), right: right.join(' ') };
}

/** The sound of the last recording sent or opened in this tab, never kept elsewhere. */
let last: { chunks: string; samples: Float32Array } | null = null;
const nameOf = (chunks: AsrChunk[]) => chunks.map((c) => c.sha256).join();

export function rememberSound(chunks: AsrChunk[], samples: Float32Array) {
	last = { chunks: nameOf(chunks), samples };
}
export const rememberedSound = (chunks: AsrChunk[]) =>
	last?.chunks === nameOf(chunks) ? last.samples : null;

/** Two browsers decode a file almost, not exactly, alike. */
const SLACK_MS = 100;

/** Whether `samples` are the recording that was cut into `chunks`. */
export function sameRecording(samples: Float32Array, chunks: AsrChunk[]): boolean {
	const pieces = cut(samples);
	return (
		pieces.length === chunks.length &&
		pieces.every(
			(p, i) => Math.abs((p.start / SAMPLE_RATE) * 1000 - chunks[i].start_ms) <= SLACK_MS
		)
	);
}

/** Plays one part of a recording at a time. */
export class Player {
	#context: AudioContext | null = null;
	#playing: AudioBufferSourceNode | null = null;

	play(samples: Float32Array, chunk: AsrChunk, ended: () => void) {
		this.stop();
		this.#context ??= new AudioContext();
		void this.#context.resume();
		const from = Math.floor((chunk.start_ms / 1000) * SAMPLE_RATE);
		const part = samples.slice(from, from + Math.ceil((chunk.ms / 1000) * SAMPLE_RATE));
		if (part.length === 0) return ended();
		const buffer = this.#context.createBuffer(1, part.length, SAMPLE_RATE);
		buffer.copyToChannel(part, 0);
		const source = this.#context.createBufferSource();
		source.buffer = buffer;
		source.connect(this.#context.destination);
		source.onended = () => {
			if (this.#playing === source) this.#playing = null;
			ended();
		};
		source.start();
		this.#playing = source;
	}
	stop() {
		const source = this.#playing;
		this.#playing = null;
		if (source) {
			source.onended = null;
			source.stop();
		}
	}
	close() {
		this.stop();
		void this.#context?.close();
		this.#context = null;
	}
}
