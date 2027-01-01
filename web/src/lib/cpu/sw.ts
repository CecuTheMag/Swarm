import type { SwUnitOutput } from '#lib/protocol/SwUnitOutput.ts';
import type { SwUnitParams } from '#lib/protocol/SwUnitParams.ts';
import { keptBlobs } from './blobs.ts';
import type { CpuPool } from './pool.ts';

/** The database a unit names, downloaded once and checked against its hash. */
export const database = keptBlobs('database');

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
