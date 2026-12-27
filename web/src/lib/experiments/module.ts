// The ready experiments as one program for the swarm (spec 0063, crates/experiments), which
// the Vite config builds. A network runs it like any program of its own.
import { api } from '#lib/api.ts';
import { toBase64 } from '#lib/bytes.ts';
import type { ProgramSummary } from '#lib/protocol/ProgramSummary.ts';
import experimentsUrl from '../../../../target/wasm32-unknown-unknown/release/experiments.wasm?url';
import { PROGRAM_NAME } from '#lib/console/kinds.ts';

/** Puts the program among the network's, where it may already be; its id there. */
export async function program(network: string): Promise<string> {
	const response = await fetch(experimentsUrl);
	if (!response.ok) throw new Error('Опитът не се зареди. Презаредете страницата.');
	const added = await api<ProgramSummary>(`/api/networks/${network}/programs`, {
		body: {
			name: PROGRAM_NAME,
			description: 'crates/experiments',
			module: toBase64(new Uint8Array(await response.arrayBuffer()))
		}
	});
	return added.id;
}
