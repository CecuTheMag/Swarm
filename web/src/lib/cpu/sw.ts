import { sha256OfBytes } from '#lib/bytes.ts';
import type { SwUnitOutput } from '#lib/protocol/SwUnitOutput.ts';
import type { SwUnitParams } from '#lib/protocol/SwUnitParams.ts';
import type { CpuPool } from './pool.ts';

// Databases by hash: a device downloads each once, however many units it computes.
const databases = new Map<string, Promise<Uint8Array>>();

/** The database a unit names, downloaded once and checked against its hash. */
export function database(sha256: string): Promise<Uint8Array> {
	let bytes = databases.get(sha256);
	if (!bytes) {
		bytes = (async () => {
			const res = await fetch(`/api/blobs/${sha256}.json`);
			if (!res.ok) throw new Error(`could not download the database: ${res.status}`);
			const data = new Uint8Array(await res.arrayBuffer());
			if ((await sha256OfBytes(data)) !== sha256) {
				throw new Error('database hash mismatch; refusing to run');
			}
			return data;
		})();
		databases.set(sha256, bytes);
		// A failed download may succeed later.
		bytes.catch(() => databases.delete(sha256));
	}
	return bytes;
}

/**
 * Runs one alignment unit on one of the pool's threads (spec 0024): a device runs
 * several at once, one per thread. Each thread reads the database once and keeps it.
 */
export async function searchCpuSw(
	pool: CpuPool,
	p: SwUnitParams,
	signal?: AbortSignal
): Promise<SwUnitOutput> {
	const data = await database(p.database);
	const result = await pool.runOne(
		{
			template: 'sw',
			database: p.database,
			// A copy per task: the thread takes ownership of what it is sent, and reads
			// it only if it has not kept this database already.
			fasta: data.slice(),
			alphabet: p.alphabet,
			query: p.sequence,
			first: p.first,
			last: p.last,
			top: p.top
		},
		signal
	);
	if (!('hits' in result)) throw new Error('the CPU thread returned no hits');
	return { hits: result.hits };
}
