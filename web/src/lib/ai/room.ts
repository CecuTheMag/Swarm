// A model that stops fitting (spec 0017). When the graphics card's memory runs out (a
// second model, a game, another window), WebGPU gives buffers that fail every later use:
// a model loaded then never answers again, while its units come back in milliseconds and
// take their job down with them.

import { UnfitError } from './check.ts';

const RUNTIME = /OrtRun|ERROR_CODE|WebGPU|GPUDevice|memory|alloc/i;

/** Whether the model's runtime failed, rather than a download, a check or „Спри“. */
function runtimeFailed(e: unknown): boolean {
	return e instanceof Error && !(e instanceof UnfitError) && RUNTIME.test(e.message);
}

/**
 * `attempt`, and once more after the device `letGo` of every model it holds. A device that
 * fails again, with nothing else of its own loaded, cannot hold this one: it is unfit for
 * the job, which goes to the others. It lets go again, so a later job finds it ready.
 */
export async function withRoom<T>(
	attempt: () => Promise<T>,
	letGo: () => Promise<void>,
	signal: AbortSignal
): Promise<T> {
	try {
		return await attempt();
	} catch (e) {
		if (signal.aborted || !runtimeFailed(e)) throw e;
	}
	await letGo();
	signal.throwIfAborted();
	try {
		return await attempt();
	} catch (e) {
		if (signal.aborted || !runtimeFailed(e)) throw e;
		await letGo();
		throw new UnfitError(`this device cannot run the model now: ${(e as Error).message}`);
	}
}
