// The JavaScript client against a real coordinator (tests/clients.rs): prints one line of JSON.
import { readFile } from 'node:fs/promises';
import { Swarm } from '../../../../web/static/clients/swarm-client.js';

const swarm = new Swarm(process.env.SWARM_URL, process.env.SWARM_KEY);
const text = (s) => new TextEncoder().encode(s);
const seen = [];
const module = new Uint8Array(await readFile(process.env.PROGRAM));
const job = await swarm.runProgram(module, { inputs: [text('one'), text('два')], name: 'fnv' });
const outputs = await job.outputs({ progress: (done, total) => seen.push([done, total]) });
const refused = async (what) => {
	try {
		await what();
		return null;
	} catch (e) {
		return [e.name, e.status ?? null, e.message];
	}
};
console.log(
	JSON.stringify({
		outputs: outputs.map((o) => [...o]),
		last: seen.at(-1),
		programs: (await swarm.programsList()).length,
		badJob: await refused(() => swarm.run('pi', { units: 0 })),
		plain: await refused(async () => new Swarm('http://swarm.example', 'swk_x')),
		shown: JSON.stringify(swarm).includes(process.env.SWARM_KEY)
	})
);
