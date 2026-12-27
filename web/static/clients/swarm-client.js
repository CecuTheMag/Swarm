// Рояк (Swarm) from JavaScript: a client in one module, for Node 20 or later, Deno and Bun.
//
//     import { Swarm } from './swarm-client.js';
//
//     const swarm = new Swarm('https://swarm.example', 'swk_...');
//     const job = await swarm.run('pi', { units: 16, samples_per_unit: 1000000, seed: 1 });
//     console.log((await job.wait()).pi);
//
// The key is made in the network's page "API". Not for a web page: whoever opens the page
// would have the key.
// SPDX-License-Identifier: GPL-3.0-or-later

/** What went wrong, in the server's words; `status` is the HTTP status, if there was one. */
export class SwarmError extends Error {
	constructor(message, status) {
		super(message);
		this.name = 'SwarmError';
		this.status = status;
	}
}

/** Every operation of a network that its key may do. */
class Operations {
	// --- made from the API's description; do not edit ---

	/** The network */
	async network() {
		return this._call('GET', await this._path('/api/networks/{id}'));
	}

	/** Waiting ones first, then by last seen. */
	async devices() {
		return this._call('GET', await this._path('/api/networks/{id}/devices'));
	}

	/** The faults the network's devices found in themselves in the last day, what was done, and patterns among them */
	async health() {
		return this._call('GET', await this._path('/api/networks/{id}/health'));
	}

	/** A model of the network sums up the day. */
	async healthSummary() {
		return this._call('POST', await this._path('/api/networks/{id}/health/summary'));
	}

	/** Fifty of the network's jobs, newest first */
	async jobs({ hidden, until } = {}) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs'), { query: { hidden, until } });
	}

	/** Queued */
	async createJob(body) {
		return this._call('POST', await this._path('/api/networks/{id}/jobs'), { body });
	}

	/** (owners): the job, its results and what only it used, for good. */
	async deleteJob(job) {
		return this._call('DELETE', await this._path('/api/networks/{id}/jobs/{job}', { job }));
	}

	/** The job */
	async getJob(job) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}', { job }));
	}

	/** (admins): puts a finished job away, or takes it back out. */
	async updateJob(job, body) {
		return this._call('PATCH', await this._path('/api/networks/{id}/jobs/{job}', { job }), { body });
	}

	/** The owner accepts the results that wait for a second device (spec 0018): for a job that stalled because only one device is online. */
	async acceptUnchecked(job) {
		return this._call('POST', await this._path('/api/networks/{id}/jobs/{job}/accept-unchecked', { job }));
	}

	/** One hit of a finished sequence-alignment job, aligned (spec 0024). Computed on request, off the async runtime: one pair, at most 5·10⁷ cells of traceback. */
	async alignment(job, { query, hit } = {}) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}/alignment', { job }), { query: { query, hit } });
	}

	/** Cancelled (or already finished) */
	async cancelJob(job) {
		return this._call('POST', await this._path('/api/networks/{id}/jobs/{job}/cancel', { job }));
	}

	/** What the job took: time, answers, and which computers worked */
	async jobEffort(job) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}/effort', { job }));
	}

	/** The image so far */
	async jobImage(job) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}/image.png', { job }));
	}

	/** The configurations ranked by the units decided so far, so the console can show the sweep while it runs. */
	async leaderboard(job) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}/leaderboard', { job }));
	}

	/** The best configuration's network. Devices never upload weights; training is deterministic, so the coordinator retrains the first run of the best configuration and gets the very weights the devices agreed on. */
	async model(job) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}/model.json', { job }));
	}

	/** (viewers): a program job's outputs, or a language-model job's answers as they are decided (spec 0017), in unit order. */
	async programsOutputs(job) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}/outputs', { job }));
	}

	/** The prompts whose picture is decided */
	async jobPictures(job) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}/pictures', { job }));
	}

	/** The accepted picture of an image job's prompt (spec 0028) */
	async jobPicture(job, index) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}/pictures/{index}', { job, index }));
	}

	/** (admins): back to the timetable the search found. */
	async timetableDrop(job) {
		return this._call('DELETE', await this._path('/api/networks/{id}/jobs/{job}/timetable', { job }));
	}

	/** (members): the edit, or null. */
	async timetableGet(job) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}/timetable', { job }));
	}

	/** (admins): saves an edit of `version`, or the first edit without one; 409 when someone saved since. */
	async timetableSave(job, body) {
		return this._call('PUT', await this._path('/api/networks/{id}/jobs/{job}/timetable', { job }), { body });
	}

	/** (members): the corrected pieces. */
	async transcriptGet(job) {
		return this._call('GET', await this._path('/api/networks/{id}/jobs/{job}/transcript', { job }));
	}

	/** (admins): corrects some pieces, all of them or none; 409 when someone changed one of them since. */
	async transcriptSave(job, body) {
		return this._call('PUT', await this._path('/api/networks/{id}/jobs/{job}/transcript', { job }), { body });
	}

	/** The network's members */
	async members() {
		return this._call('GET', await this._path('/api/networks/{id}/members'));
	}

	/** (viewers). */
	async programsList() {
		return this._call('GET', await this._path('/api/networks/{id}/programs'));
	}

	/** (admins): 201 for a new program, 200 when the network already had this module. */
	async programsCreate(body) {
		return this._call('POST', await this._path('/api/networks/{id}/programs'), { body });
	}

	/** (admins): asks for review for the public network. */
	async programsAskReview(program) {
		return this._call('POST', await this._path('/api/networks/{id}/programs/{program}/review', { program }));
	}

	/** Whether such a job can run now */
	async ready({ template, model, iterations, job } = {}) {
		return this._call('GET', await this._path('/api/networks/{id}/ready'), { query: { template, model, iterations, job } });
	}

	/** One piece of a recording. */
	async recordingsUpload(body) {
		return this._call('POST', await this._path('/api/networks/{id}/recordings'), { body });
	}

	/** (members). */
	async schoolsList() {
		return this._call('GET', await this._path('/api/networks/{id}/schools'));
	}

	/** (admins). */
	async schoolsCreate(body) {
		return this._call('POST', await this._path('/api/networks/{id}/schools'), { body });
	}

	/** (admins). Jobs searched for it keep their own copy. */
	async schoolsDelete(school) {
		return this._call('DELETE', await this._path('/api/networks/{id}/schools/{school}', { school }));
	}

	/** (members). */
	async schoolsGet(school) {
		return this._call('GET', await this._path('/api/networks/{id}/schools/{school}', { school }));
	}

	/** (admins): saves an edit of `version`; 409 when someone saved since. */
	async schoolsSave(school, body) {
		return this._call('PUT', await this._path('/api/networks/{id}/schools/{school}', { school }), { body });
	}

	/** (admins): the room a network's jobs take, and what a setting would free. Changes nothing. */
	async storage({ days } = {}) {
		return this._call('GET', await this._path('/api/networks/{id}/storage'), { query: { days } });
	}

	/** The network's latest team runs */
	async teamsList() {
		return this._call('GET', await this._path('/api/networks/{id}/teams'));
	}

	/** Started */
	async teamsStart(body) {
		return this._call('POST', await this._path('/api/networks/{id}/teams'), { body });
	}

	/** The run */
	async teamsGet(run) {
		return this._call('GET', await this._path('/api/networks/{id}/teams/{run}', { run }));
	}

	/** Cancelled (or already ended) */
	async teamsCancel(run) {
		return this._call('POST', await this._path('/api/networks/{id}/teams/{run}/cancel', { run }));
	}

	/** What the run's jobs took together */
	async teamsEffort(run) {
		return this._call('GET', await this._path('/api/networks/{id}/teams/{run}/effort', { run }));
	}

	/** Idle telemetry of the network's devices during opening hours */
	async telemetry({ from, to, open_from, open_to, weekdays } = {}) {
		return this._call('GET', await this._path('/api/networks/{id}/telemetry'), { query: { from, to, open_from, open_to, weekdays } });
	}

	// --- end ---
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** One network, through its key. */
export class Swarm extends Operations {
	#key;
	#network;

	constructor(url, key, { timeout = 60_000 } = {}) {
		super();
		const { protocol, hostname, origin } = new URL(url);
		const local = ['localhost', '127.0.0.1', '[::1]'].includes(hostname);
		if (protocol !== 'https:' && !(protocol === 'http:' && local)) {
			throw new SwarmError('the address must begin with https://');
		}
		if (!/^[\x21-\x7e]+$/.test(key ?? '')) {
			throw new SwarmError('the key is missing or has strange characters');
		}
		this.url = origin;
		this.timeout = timeout;
		this.#key = key;
	}

	async networkId() {
		this.#network ??= (await this._call('GET', '/api/key')).id;
		return this.#network;
	}

	async _path(path, values = {}) {
		const all = { id: await this.networkId(), ...values };
		return path.replace(/\{(\w+)\}/g, (_, name) => encodeURIComponent(all[name]));
	}

	async _call(method, path, { query = {}, body } = {}) {
		const url = new URL(this.url + path);
		for (const [name, value] of Object.entries(query)) {
			if (value !== undefined && value !== null) url.searchParams.set(name, value);
		}
		const headers = { authorization: `Bearer ${this.#key}` };
		if (body instanceof Uint8Array) {
			headers['content-type'] = 'application/octet-stream';
		} else if (body !== undefined) {
			headers['content-type'] = 'application/json';
			body = JSON.stringify(body);
		}
		// Only what reads is tried again: a job must not start twice.
		const tries = method === 'GET' ? 5 : 1;
		for (let attempt = 1; ; attempt++) {
			let failure;
			try {
				// The key goes to the address it was given for, and nowhere else.
				const signal = AbortSignal.timeout(this.timeout);
				const response = await fetch(url, { method, headers, body, redirect: 'manual', signal });
				if (response.ok) {
					const data = new Uint8Array(await response.arrayBuffer());
					if (data.length === 0) return null;
					const json = response.headers.get('content-type')?.startsWith('application/json');
					return json ? JSON.parse(new TextDecoder().decode(data)) : data;
				}
				failure = new SwarmError(await reason(response), response.status);
			} catch (e) {
				failure = new SwarmError(`no connection to ${this.url}: ${e.cause?.message ?? e.message}`);
			}
			const again = failure.status === undefined || [429, 502, 503, 504].includes(failure.status);
			if (attempt === tries || !again) throw failure;
			await sleep(Math.min(1000 * 2 ** (attempt - 1), 8000));
		}
	}

	/** Starts a job and returns it at once; `await job.wait()` gives its result. */
	async run(template, params, { quorum } = {}) {
		return new Job(this, await this.createJob({ template, params, quorum }));
	}

	/** A job started before. */
	async job(id) {
		return new Job(this, await this.getJob(id));
	}

	/** Runs a WebAssembly program (its bytes): once for each of `inputs` (Uint8Array), or `count`
	 *  times with the number (4 bytes, little-endian) and `args`. */
	async runProgram(module, { inputs, count, args = new Uint8Array(), name = 'program', quorum } = {}) {
		const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', module));
		const sha256 = [...digest].map((b) => b.toString(16).padStart(2, '0')).join('');
		const program =
			(await this.programsList()).find((p) => p.sha256 === sha256) ??
			(await this.programsCreate({ name, module: toBase64(module) }));
		const params = inputs
			? { program: program.id, inputs: inputs.map(toBase64) }
			: { program: program.id, count, args: toBase64(args) };
		return this.run('program', params, { quorum });
	}

	/** Searches sequences: `queries` is { name: letters }, `database` a FASTA text. */
	search(queries, database, { alphabet = 'protein', top = 10 } = {}) {
		const list = Object.entries(queries).map(([name, sequence]) => ({ name, sequence }));
		return this.run('sw', { alphabet, queries: list, database, top });
	}

	/** Asks a language model; one prompt or a list, each a part of its own. */
	ask(prompts, model, { system, maxNewTokens = 256 } = {}) {
		return this.run('ai', { model, prompts: [prompts].flat(), system, max_new_tokens: maxNewTokens });
	}
}

/** A job: `info` is what the server last said of it. */
export class Job {
	constructor(swarm, info) {
		this.swarm = swarm;
		this.info = info;
		this.id = info.id;
	}

	async refresh() {
		return (this.info = await this.swarm.getJob(this.id));
	}

	/** Waits until the job is done and returns its result. `progress(done, total)` is called
	 *  whenever more parts are ready; `timeout` is in milliseconds. */
	async wait({ timeout = Infinity, progress } = {}) {
		const start = Date.now();
		let seen = -1;
		for (let pause = 500; ; pause = Math.min(pause * 1.5, 5000)) {
			const { status, units_done, units_total, result, error } = await this.refresh();
			if (units_done !== seen) progress?.(units_done, units_total);
			seen = units_done;
			if (status === 'done') return result;
			if (status === 'failed') throw new SwarmError(error || 'the job failed');
			if (Date.now() - start > timeout) {
				throw new SwarmError(`not ready after ${timeout} ms; the job goes on`);
			}
			await sleep(pause);
		}
	}

	/** Waits, then gives the parts' outputs in order: bytes of a program, text of a model. */
	async outputs(options) {
		await this.wait(options);
		const { outputs } = await this.swarm.programsOutputs(this.id);
		if (this.info.template !== 'program') return outputs;
		return outputs.map((o) => o && Uint8Array.from(atob(o), (c) => c.charCodeAt(0)));
	}

	async stop() {
		return (this.info = await this.swarm.cancelJob(this.id));
	}
}

function toBase64(bytes) {
	let text = '';
	for (let i = 0; i < bytes.length; i += 8192) {
		text += String.fromCharCode(...bytes.subarray(i, i + 8192));
	}
	return btoa(text);
}

async function reason(response) {
	if (response.status >= 300 && response.status < 400) {
		return `the address leads elsewhere (${response.headers.get('location')}); give that one`;
	}
	try {
		const said = await response.json();
		return String(said.error?.message ?? said.error ?? said.message);
	} catch {
		return `the server answered ${response.status}`;
	}
}
