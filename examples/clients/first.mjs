import { Swarm } from '../../web/static/clients/swarm-client.js';

const swarm = new Swarm(process.env.SWARM_URL, process.env.SWARM_KEY);
const job = await swarm.run('pi', { units: 16, samples_per_unit: 1_000_000, seed: 1 });
console.log((await job.wait()).pi);
