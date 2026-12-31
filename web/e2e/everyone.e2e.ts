// Spec 0048: every page of the site is checked against WCAG 2.2 AA, light and dark, at the
// width of a computer and of a phone, and is all in English for who chose it (spec 0049:
// hence the English names below). The list of pages comes from the source, so a new
// page cannot be forgotten.

import { globSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
import { check } from './a11y.ts';
import { untranslated } from './in-english.ts';
import { createNetwork, deleteNetwork, PUBLIC_NETWORK, SUBMIT_HEADERS } from './submit.ts';

const ROUTES = globSync('src/routes/**/+page.svelte').map(
	(f) => f.replace(/^src\/routes/, '').replace(/\/\+page\.svelte$/, '') || '/'
);
// eslint-disable-next-line no-empty-pattern
test.beforeEach(({}, testInfo) => {
	test.skip(testInfo.project.name !== 'cpu', 'the rules are the same in every browser');
	test.setTimeout(360_000);
});

/** Pages anyone can open, and where. */
const OPEN: Record<string, string> = {
	'/': '/',
	'/guide': '/guide',
	'/worker': '/worker',
	'/download': '/download',
	'/join': '/join',
	'/login': '/login',
	'/access': '/access',
	'/privacy': '/privacy',
	'/verify': '/verify',
	'/dashboard': '/dashboard',
	'/docs/api': '/docs/api',
	'/selftest': '/selftest',
	'/password/[token]': '/password/none'
};
/** Pages that need something to show: visited one by one below. */
const WITH_DATA = [
	'/join/[code]',
	'/invite/[token]',
	'/render/[id]',
	'/app/n/[id]/schools/[school]',
	'/app/n/[id]/teams/[run]',
	...[
		'',
		'/timetable',
		'/experiment',
		'/answers',
		'/transcript',
		'/pictures',
		'/tests',
		'/code',
		'/alignment'
	].map((view) => `/app/n/[id]/jobs/[job]${view}`)
];
const CONSOLE = ROUTES.filter((r) => /^\/app(\/(admin|admin\/changes|me))?$/.test(r));
const NETWORK = ROUTES.filter((r) => /^\/app\/n\/\[id\](\/[^[]*)?$/.test(r));

test('no page is left out', () => {
	expect([...Object.keys(OPEN), ...WITH_DATA, ...CONSOLE, ...NETWORK].sort()).toEqual(
		[...ROUTES].sort()
	);
});

const MISSING = /was not found|There is no such/;

/** Visits the pages, then says everything that was found on all of them. */
async function visit(page: Page, pages: Record<string, string>) {
	const report: Record<string, string[]> = {};
	for (const [route, path] of Object.entries(pages)) {
		const found = [...(await check(page, path)), ...(await untranslated(page, path))];
		// A check of "no such job" says nothing about the job's page.
		if (
			!/none$|not there$/.test(`${path} ${route}`) &&
			(await page.getByText(MISSING).count()) > 0
		) {
			found.push('the page has nothing to show');
		}
		if (found.length > 0) report[route] = found;
	}
	expect(report).toEqual({});
}

/** A signed-in person's new network and a way to call the API as them. */
async function network(page: Page, name: string) {
	const { url, link } = await createNetwork(page, name);
	const base = new URL(url).pathname;
	const api = `/api/networks/${base.split('/').at(-1)}`;
	const send = <T>(path: string, body: unknown) =>
		page.evaluate(
			async ([path, body]) => {
				const res = await fetch(path, {
					method: 'POST',
					headers: { 'content-type': 'application/json' },
					body
				});
				if (!res.ok) throw new Error(`${path}: ${await res.text()}`);
				return res.json() as Promise<T>;
			},
			[api + path, JSON.stringify(body)] as const
		);
	const job = async (template: string, params: unknown) =>
		(await send<{ id: string }>('/jobs', { template, params })).id;
	return { url, link, base, api, send, job };
}

test('what a visitor sees can be used by everyone', async ({ page, browser }) => {
	const { url, link, send } = await network(page, 'For everyone');
	const { token } = await send<{ token: string }>('/invites', {
		email: 'everyone@swarm.test',
		role: 'viewer'
	});
	const params = { width: 64, height: 36, tile: 16, spp: 2, passes: 1, seed: 5 };
	const res = await page.request.post('/api/jobs', {
		headers: SUBMIT_HEADERS,
		data: { template: 'pt', params }
	});
	const render = ((await res.json()) as { id: string }).id;
	const visitor = await browser.newContext({ storageState: { cookies: [], origins: [] } });
	try {
		await visit(await visitor.newPage(), {
			...OPEN,
			'/join/[code]': new URL(link).pathname,
			'/invite/[token]': `/invite/${token}`,
			'/render/[id]': `/render/${render}`,
			'/render/[id] that is not there': `/render/${PUBLIC_NETWORK}`
		});
	} finally {
		await page.evaluate(
			(path) => fetch(path, { method: 'POST' }),
			`/api/networks/${PUBLIC_NETWORK}/jobs/${render}/cancel`
		);
		await deleteNetwork(page, url);
	}
});

test('the console can be used by everyone', async ({ page }) => {
	const { url, base, job } = await network(page, 'A console for everyone');
	await job('pi', { units: 4, samples_per_unit: 65536, seed: 1 });
	try {
		await visit(page, {
			...Object.fromEntries(CONSOLE.map((r) => [r, r])),
			...Object.fromEntries(NETWORK.map((r) => [r, r.replace('/app/n/[id]', base)]))
		});
	} finally {
		await deleteNetwork(page, url);
	}
});

test('the page of every kind of job can be used by everyone', async ({ page }) => {
	const { url, base, api, send, job } = await network(page, 'Jobs for everyone');
	await page.goto(`${url}/start/timetable`);
	await page.getByTestId('sample').check();
	await page.getByTestId('start').click();
	await page.waitForURL(/\/jobs\/[0-9a-f-]+\/timetable$/);
	const timetable = new URL(page.url()).pathname.split('/').at(-2)!;
	await page.goto(`${url}/start/experiment`);
	await page.getByTestId('start').click();
	await page.waitForURL(/\/jobs\/[0-9a-f-]+\/experiment$/);
	const experiment = new URL(page.url()).pathname.split('/').at(-2)!;

	const sound = await page.evaluate(async (path) => {
		const res = await fetch(path, {
			method: 'POST',
			headers: { 'content-type': 'application/octet-stream' },
			body: new Uint8Array(16_000).fill(0x55)
		});
		return res.json() as Promise<{ sha256: string; ms: number }>;
	}, `${api}/recordings`);
	const says = (name: string) => `def test_${name}():\n    assert two() == 2\n`;
	const writer = 'qwen4-35b-a3b-ud-iq2_xxs';
	const jobs = {
		'': await job('nn', {
			dataset: 'glyphs',
			steps: 20,
			hidden: [8],
			layers: [1],
			learning_rate: [0.1],
			batch: [16],
			seeds: 1,
			seed: 1
		}),
		'/timetable': timetable,
		'/experiment': experiment,
		'/answers': await job('ai', {
			model: 'hf-internal-testing/tiny-random-LlamaForCausalLM',
			prompts: ['One', 'Two'],
			max_new_tokens: 16
		}),
		'/transcript': await job('asr', {
			model: 'Xenova/tiny-random-WhisperForConditionalGeneration',
			language: 'bg',
			chunks: [{ sha256: sound.sha256, start_ms: 0, ms: sound.ms }],
			name: 'Lesson'
		}),
		'/pictures': await job('img', { model: 'test-sketch', prompts: ['a house'], seed: 1 }),
		'/tests': await job('pytest', {
			tasks: [{ id: 'two', solution: 'def two():\n    return 2\n', tests: says('two') }]
		}),
		'/code': await job('code', {
			model: writer,
			tasks: [{ id: 'two', statement: 'Return 2.', visible: says('seen'), hidden: says('unseen') }]
		}),
		'/alignment': await job('sw', {
			alphabet: 'dna',
			queries: [{ name: 'q', sequence: 'ACGTACGT' }],
			database: '>a\nACGTACGTAC\n',
			top: 5
		})
	};
	await page.goto(`${url}/schools`);
	await page.getByTestId('school-file').setInputFiles({
		name: 'School.csv',
		mimeType: 'text/csv',
		buffer: Buffer.from(
			'Class;Subject;Teacher;Lessons per week\n8A;Mathematics;Ivanova;4\n8A;Physics;Petrov;2\n'
		)
	});
	await page.waitForURL(/\/schools\/[0-9a-f-]{36}$/);
	const school = new URL(page.url()).pathname;
	const run = await send<{ id: string }>('/teams', {
		model: writer,
		goal: 'A function that returns 2.',
		tests: says('two')
	});
	try {
		await visit(page, {
			...Object.fromEntries(
				Object.entries(jobs).map(([view, id]) => [
					`/app/n/[id]/jobs/[job]${view}`,
					`${base}/jobs/${id}${view}`
				])
			),
			'/app/n/[id]/schools/[school]': school,
			'/app/n/[id]/teams/[run]': `${base}/teams/${run.id}`
		});
	} finally {
		await deleteNetwork(page, url);
	}
});
