import { sha256OfBytes } from '#lib/bytes.ts';

/** How many of each kind a device keeps: those of the jobs it computes now, and no more. */
const KEPT = 4;

/**
 * What several units share, by hash: loaded once, however many units need it. Only the latest
 * few stay in memory: each may be 16 MB, and a page may compute for days.
 */
export function keepLatest<T>(
	load: (sha256: string) => Promise<T>
): (sha256: string) => Promise<T> {
	const kept = new Map<string, Promise<T>>();
	return (sha256) => {
		const loaded = kept.get(sha256) ?? load(sha256);
		// A Map lists its keys by age: put last, it is the last to go.
		kept.delete(sha256);
		kept.set(sha256, loaded);
		if (kept.size > KEPT) kept.delete(kept.keys().next().value!);
		// A failed download may succeed later.
		loaded.catch(() => {
			if (kept.get(sha256) === loaded) kept.delete(sha256);
		});
		return loaded;
	};
}

/** Input files of the coordinator, each checked against its hash. */
export const keptBlobs = (what: string) => keepLatest((sha256) => download(what, sha256));

async function download(what: string, sha256: string): Promise<Uint8Array> {
	const res = await fetch(`/api/blobs/${sha256}.json`);
	if (!res.ok) throw new Error(`could not download the ${what}: ${res.status}`);
	const data = new Uint8Array(await res.arrayBuffer());
	if ((await sha256OfBytes(data)) !== sha256) {
		throw new Error(`${what} hash mismatch; refusing to run`);
	}
	return data;
}
