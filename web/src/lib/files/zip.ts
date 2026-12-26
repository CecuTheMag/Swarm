// The part of ZIP that office files need (spec 0045): written without compression, read
// with it. No encryption, no ZIP64, no split archives.

const TABLE = Uint32Array.from({ length: 256 }, (_, n) => {
	for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1;
	return n >>> 0;
});

export function crc32(bytes: Uint8Array): number {
	let c = 0xffffffff;
	for (const b of bytes) c = TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
	return (c ^ 0xffffffff) >>> 0;
}

/** An archive of `files`, by path, in the order given. */
export function zip(files: Record<string, string>): Uint8Array<ArrayBuffer> {
	const utf8 = new TextEncoder();
	const local: Uint8Array[] = [];
	const central: Uint8Array[] = [];
	let offset = 0;
	const entries = Object.entries(files);
	for (const [path, text] of entries) {
		const name = utf8.encode(path);
		const data = utf8.encode(text);
		// What both headers share, from „version needed“ to the length of the extra field.
		const common = new DataView(new ArrayBuffer(26));
		common.setUint16(0, 20, true);
		common.setUint16(2, 0x0800, true); // names are UTF-8
		common.setUint16(4, 0, true); // stored
		common.setUint16(8, 0x21, true); // 1 January 1980: the same content, the same file
		common.setUint32(10, crc32(data), true);
		common.setUint32(14, data.length, true);
		common.setUint32(18, data.length, true);
		common.setUint16(22, name.length, true);
		const shared = new Uint8Array(common.buffer);
		local.push(Uint8Array.of(0x50, 0x4b, 3, 4), shared, name, data);
		const rest = new DataView(new ArrayBuffer(14));
		rest.setUint32(10, offset, true);
		central.push(Uint8Array.of(0x50, 0x4b, 1, 2, 20, 0), shared, new Uint8Array(rest.buffer), name);
		offset += 30 + name.length + data.length;
	}
	const size = central.reduce((n, part) => n + part.length, 0);
	const end = new DataView(new ArrayBuffer(22));
	end.setUint32(0, 0x06054b50, true);
	end.setUint16(8, entries.length, true);
	end.setUint16(10, entries.length, true);
	end.setUint32(12, size, true);
	end.setUint32(16, offset, true);
	const out = new Uint8Array(offset + size + 22);
	let at = 0;
	for (const part of [...local, ...central, new Uint8Array(end.buffer)]) {
		out.set(part, at);
		at += part.length;
	}
	return out;
}

/** What an archive may unpack to, in all: a small file can claim to hold gigabytes. */
export const MAX_UNPACKED = 30_000_000;

export class BadZip extends Error {}

/**
 * The texts of an archive's files whose path `wanted` accepts. Throws `BadZip` for what
 * is no archive, is cut short, or unpacks to more than `max` bytes.
 */
export async function unzip(
	bytes: Uint8Array<ArrayBuffer>,
	wanted: (path: string) => boolean,
	max = MAX_UNPACKED
): Promise<Map<string, string>> {
	const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
	const files = new Map<string, string>();
	const utf8 = new TextDecoder();
	let left = max;
	try {
		// The end record is last, before a comment of at most 65,535 bytes.
		let end = bytes.length - 22;
		while (view.getUint32(end, true) !== 0x06054b50) {
			if (bytes.length - --end > 65_557) throw new BadZip('no archive');
		}
		const count = view.getUint16(end + 10, true);
		let at = view.getUint32(end + 16, true);
		for (let i = 0; i < count; i++) {
			if (view.getUint32(at, true) !== 0x02014b50) throw new BadZip('no directory');
			const flags = view.getUint16(at + 8, true);
			const method = view.getUint16(at + 10, true);
			const packed = view.getUint32(at + 20, true);
			const nameLength = view.getUint16(at + 28, true);
			const local = view.getUint32(at + 42, true);
			const path = utf8.decode(bytes.subarray(at + 46, at + 46 + nameLength));
			at += 46 + nameLength + view.getUint16(at + 30, true) + view.getUint16(at + 32, true);
			if (!wanted(path)) continue;
			if (flags & 1) throw new BadZip('encrypted');
			const start =
				local + 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true);
			if (start + packed > bytes.length) throw new BadZip('cut short');
			const data = bytes.subarray(start, start + packed);
			if (method !== 0 && method !== 8) throw new BadZip('unknown compression');
			const content = method === 0 ? data : await inflate(data, left);
			left -= content.length;
			if (left < 0) throw new BadZip('too large');
			files.set(path, utf8.decode(content));
		}
	} catch (e) {
		// Offsets outside the file, and data the browser cannot unpack.
		throw e instanceof BadZip ? e : new BadZip(String(e));
	}
	return files;
}

/** Unpacks at most `max` bytes, stopping as soon as there are more. */
async function inflate(data: Uint8Array<ArrayBuffer>, max: number): Promise<Uint8Array> {
	const reader = new Blob([data])
		.stream()
		.pipeThrough(new DecompressionStream('deflate-raw'))
		.getReader();
	const parts: Uint8Array[] = [];
	let size = 0;
	for (;;) {
		const { done, value } = await reader.read();
		if (done) break;
		size += value.length;
		if (size > max) {
			await reader.cancel();
			throw new BadZip('too large');
		}
		parts.push(value);
	}
	const out = new Uint8Array(size);
	let at = 0;
	for (const part of parts) {
		out.set(part, at);
		at += part.length;
	}
	return out;
}
