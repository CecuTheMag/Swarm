import { ttOutput } from '#lib/tt.ts';
import type { TtUnitOutput } from '#lib/protocol/TtUnitOutput.ts';
import type { TtUnitParams } from '#lib/protocol/TtUnitParams.ts';
import { keptBlobs } from './blobs.ts';
import type { CpuPool } from './pool.ts';

/** The school a unit names, downloaded once and checked against its hash. */
const school = keptBlobs('school');

/**
 * Runs one timetable search on one of the pool's threads (spec 0013). A search cannot
 * be split across threads without changing it, so a device runs several at once, one
 * per thread (WorkerSession's lanes).
 */
export async function solveCpuTt(
	pool: CpuPool,
	p: TtUnitParams,
	signal?: AbortSignal
): Promise<TtUnitOutput> {
	const data = await school(p.school);
	const result = await pool.runOne(
		// A copy per task: the thread takes ownership of what it is sent.
		{
			template: 'tt',
			school: data.slice(),
			seed: p.seed,
			index: p.index,
			iterations: p.iterations
		},
		signal
	);
	if (!('slots' in result)) throw new Error('the CPU thread returned no timetable');
	return ttOutput(result);
}
