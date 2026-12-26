// Sound for speech to text (spec 0036): a recording as 16 kHz mono samples, cut into
// pieces Whisper hears whole, each sent as one G.711 μ-law byte a sample.

export const SAMPLE_RATE = 16_000;
/** Pieces end at the quietest moment between these, so a word is seldom cut. */
const SHORTEST = 18 * SAMPLE_RATE;
const LONGEST = 28 * SAMPLE_RATE;
/** Loudness is judged over 20 ms. */
const FRAME = SAMPLE_RATE / 50;
/** A frame quieter than this (−54 dB) is silence; Whisper makes words up for silence. */
const SILENCE = 0.002;
/** A cut falls in the middle of the quietest 300 ms. */
const PAUSE_FRAMES = 15;

export interface Piece {
	/** Samples `[start, end)` of the recording. */
	start: number;
	end: number;
}

function loudness(samples: Float32Array): Float32Array {
	const out = new Float32Array(Math.ceil(samples.length / FRAME));
	for (let f = 0; f < out.length; f++) {
		const end = Math.min(samples.length, (f + 1) * FRAME);
		let sum = 0;
		for (let i = f * FRAME; i < end; i++) sum += samples[i] * samples[i];
		out[f] = Math.sqrt(sum / (end - f * FRAME));
	}
	return out;
}

/** The recording's pieces in order, at most 28 s each, long silences left out. */
export function cut(samples: Float32Array): Piece[] {
	const loud = loudness(samples);
	const pieces: Piece[] = [];
	const n = loud.length;
	let from = 0;
	while (from < n) {
		// Silence before the speech goes, but for a short breath.
		let first = from;
		while (first < n && loud[first] < SILENCE) first++;
		if (first === n) break;
		from = Math.max(from, first - PAUSE_FRAMES);
		let to = n;
		if (n - from > LONGEST / FRAME) {
			let quietest = Infinity;
			const last = from + LONGEST / FRAME - PAUSE_FRAMES;
			for (let f = from + SHORTEST / FRAME; f <= last; f++) {
				let sum = 0;
				for (let i = f; i < f + PAUSE_FRAMES; i++) sum += loud[i];
				if (sum < quietest) {
					quietest = sum;
					to = f + Math.floor(PAUSE_FRAMES / 2);
				}
			}
		}
		let end = to;
		while (end > from && loud[end - 1] < SILENCE) end--;
		end = Math.min(to, end + PAUSE_FRAMES);
		pieces.push({ start: from * FRAME, end: Math.min(samples.length, end * FRAME) });
		from = to;
	}
	return pieces;
}

export function encodeUlaw(samples: Float32Array): Uint8Array<ArrayBuffer> {
	const out = new Uint8Array(samples.length);
	for (let i = 0; i < samples.length; i++) {
		let s = Math.max(-32635, Math.min(32635, Math.round(samples[i] * 32768)));
		const sign = s < 0 ? 0x80 : 0;
		if (s < 0) s = -s;
		s += 132;
		let exponent = 7;
		for (let mask = 0x4000; exponent > 0 && !(s & mask); mask >>= 1) exponent--;
		out[i] = ~(sign | (exponent << 4) | ((s >> (exponent + 3)) & 15));
	}
	return out;
}

export function decodeUlaw(bytes: Uint8Array): Float32Array {
	const out = new Float32Array(bytes.length);
	for (let i = 0; i < bytes.length; i++) {
		const b = ~bytes[i] & 255;
		const s = ((((b & 15) << 3) + 132) << ((b >> 4) & 7)) - 132;
		out[i] = (b & 0x80 ? -s : s) / 32768;
	}
	return out;
}

/** An audio or video file's sound as the browser decodes it, 16 kHz mono. */
export async function decodeFile(file: Blob): Promise<Float32Array> {
	// A context at 16 kHz resamples what it decodes.
	const context = new OfflineAudioContext(1, 1, SAMPLE_RATE);
	const sound = await context.decodeAudioData(await file.arrayBuffer());
	const mono = sound.getChannelData(0).slice();
	for (let c = 1; c < sound.numberOfChannels; c++) {
		const channel = sound.getChannelData(c);
		for (let i = 0; i < mono.length; i++) mono[i] += channel[i];
	}
	if (sound.numberOfChannels > 1) {
		for (let i = 0; i < mono.length; i++) mono[i] /= sound.numberOfChannels;
	}
	return mono;
}
