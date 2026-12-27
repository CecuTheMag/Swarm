<script lang="ts">
	// What an experiment gave (spec 0063): a chart of any result against any setting, the course
	// of one run, the table, and a file for Excel. It fills in as the devices finish.
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText, isMissing } from '#lib/api.ts';
	import { jobError } from '#lib/console/job-error.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import ReadyNote from '#lib/console/ReadyNote.svelte';
	import TellMe from '#lib/console/TellMe.svelte';
	import { heading } from '#lib/experiments/experiments.ts';
	import PointChart from '#lib/experiments/PointChart.svelte';
	import { readResults, resultsXlsx, varying } from '#lib/experiments/results.ts';
	import { saveFile } from '#lib/files/save.ts';
	import { XLSX_TYPE } from '#lib/files/xlsx.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import { rail } from '#lib/ui/rail.ts';
	import type { JobOutputs } from '#lib/protocol/JobOutputs.ts';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);
	const jobId = $derived(page.params.job!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);
	const base = $derived(`/api/networks/${id}/jobs/${jobId}`);

	/** Rows of the table on the page; the file has them all. */
	const SHOWN = 200;

	let job = $state<JobSummary | null>(null);
	let outputs = $state.raw<(string | null)[]>([]);
	let error = $state<string | null>(null);
	let missing = $state(false);
	// Not reactive on purpose: how many parts the outputs had when they were read, and when.
	let read = { parts: -1, at: 0 };

	async function load() {
		try {
			const j = await api<JobSummary>(base);
			const over = j.status !== 'queued' && j.status !== 'running';
			// A thousand runs are megabytes: read again at the end, and seldom until then.
			const wait = Math.max(1_500, j.units_total * 40);
			if (j.units_done !== read.parts && (over || Date.now() - read.at >= wait)) {
				outputs = (await api<JobOutputs>(`${base}/outputs`)).outputs;
				read = { parts: j.units_done, at: Date.now() };
			}
			job = j;
			error = null;
		} catch (e) {
			if (isMissing(e)) missing = true;
			else error = failureText(e);
		}
	}
	$effect(() => {
		void load();
		const timer = setInterval(() => {
			if (!job || job.status === 'queued' || job.status === 'running') void load();
		}, 2000);
		return () => clearInterval(timer);
	});

	const running = $derived(job?.status === 'queued' || job?.status === 'running');
	const statusText: Record<string, string> = {
		queued: 'чака устройства',
		running: 'смята се',
		done: 'готов',
		failed: 'неуспешен'
	};
	const results = $derived(readResults(outputs));
	const experiment = $derived(results.experiment);
	const runs = $derived(results.runs);
	const vary = $derived(experiment && runs.length > 0 ? varying(runs, experiment) : [0]);

	// What the chart shows: chosen here, or what the experiment is about.
	let pickedX = $state<number | null>(null);
	let pickedY = $state<number | null>(null);
	let pickedRow = $state<number | null>(null);
	const x = $derived(pickedX ?? vary[0]);
	const y = $derived(pickedY ?? experiment?.show ?? 0);
	const points = $derived(
		runs.flatMap((r): [number, number][] => {
			const v = r.out[y];
			return v === null || v === undefined ? [] : [[r.in[x], v]];
		})
	);
	const shown = $derived(
		runs.find((r) => r.row === pickedRow) ?? runs[Math.floor((runs.length - 1) / 2)]
	);
	const number = (v: number | null) =>
		v === null ? '–' : v.toLocaleString('bg-BG', { maximumSignificantDigits: 5 });
	/** A run by what sets it apart. */
	const describe = (r: (typeof runs)[number]) =>
		`Ред ${r.row}: ${vary.map((i) => `${experiment!.settings[i].label} ${number(r.in[i])}`).join(', ')}`;

	const excel = () =>
		saveFile(`${experiment!.name}.xlsx`, XLSX_TYPE, resultsXlsx(experiment!, runs, shown));
	async function stop() {
		try {
			await api(`${base}/cancel`, { body: {} });
			await load();
		} catch (e) {
			error = failureText(e);
		}
	}
</script>

<svelte:head>
	<title>{experiment?.name ?? 'Опит'} · {network.name} · Рояк</title>
</svelte:head>

<a class="back" href={resolve('/app/n/[id]/jobs', { id })}>
	<Icon name="arrow" size={14} /> Задачи
</a>

{#if missing}
	<div class="card">
		<h2>Задачата не е намерена</h2>
		<p class="muted">Може да е изтрита или да е от друга мрежа.</p>
	</div>
{:else if job}
	<section class="card head" data-testid="experiment" data-status={job.status}>
		<div class="title">
			<span class="icon"><Icon name="atom" size={22} /></span>
			<div>
				<h2>{experiment?.name ?? 'Опит с много настройки'}</h2>
				<p class="muted">{job.units_done} от {job.units_total} реда</p>
			</div>
			<span
				class="badge"
				class:live={job.status === 'running'}
				class:ok={job.status === 'done'}
				class:bad={job.status === 'failed'}
			>
				{job.error === 'cancelled' ? 'спрян' : statusText[job.status]}
			</span>
		</div>
		<div class="progress" aria-hidden="true">
			<div style:width="{(100 * job.units_done) / Math.max(job.units_total, 1)}%"></div>
		</div>
		<div class="actions">
			{#if runs.length > 0}
				<button onclick={excel} data-testid="results-excel">Изтегли за Excel</button>
			{/if}
			<a class="button secondary" href={resolve('/app/n/[id]/start/experiment', { id })}>
				Нов опит
			</a>
			{#if admin && running}
				<ConfirmButton label="Спри" confirm="Да се спре ли задачата?" onconfirm={stop} />
			{/if}
		</div>
		{#if running}
			<ReadyNote
				job={job.id}
				which="Опити може да смята всеки компютър или телефон с отворена страница на Рояк."
			/>
			<TellMe job={job.id} name={experiment?.name ?? 'Опит'} />
		{/if}
		{#if jobError(job)}<p class="notice bad">{jobError(job)}</p>{/if}
		{#if results.failed.length > 0}
			<p class="notice bad" data-testid="failed-rows">
				Без резултат са редове: {results.failed.slice(0, 20).join(', ')}{results.failed.length > 20
					? '…'
					: ''}.
			</p>
		{/if}
	</section>
	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

	{#if experiment && shown}
		<div class="charts">
			<section class="card">
				<h3>Какво се променя</h3>
				<div class="picks">
					<label>
						Резултат
						<select
							value={y}
							onchange={(e) => (pickedY = Number(e.currentTarget.value))}
							data-testid="chart-y"
						>
							{#each experiment.outputs as o, i (o.key)}<option value={i}>{o.label}</option>{/each}
						</select>
					</label>
					<label>
						Според
						<select
							value={x}
							onchange={(e) => (pickedX = Number(e.currentTarget.value))}
							data-testid="chart-x"
						>
							{#each experiment.settings as s, i (s.key)}<option value={i}>
									{heading(s)}
								</option>{/each}
						</select>
					</label>
				</div>
				<PointChart
					{points}
					x={heading(experiment.settings[x])}
					y={experiment.outputs[y].label}
					label="{experiment.outputs[y].label} според „{experiment.settings[x].label}“"
					dots
					testid="result-chart"
				/>
				{#if points.length === 0}
					<p class="muted">В тези редове този резултат няма стойност.</p>
				{/if}
			</section>
			<section class="card">
				<h3>{experiment.curve.title}</h3>
				<div class="picks">
					<label>
						Кой ред
						<select
							value={shown.row}
							onchange={(e) => (pickedRow = Number(e.currentTarget.value))}
							data-testid="chart-row"
						>
							{#each runs as r (r.row)}<option value={r.row}>{describe(r)}</option>{/each}
						</select>
					</label>
				</div>
				<PointChart
					points={shown.curve[0].map((v, i): [number, number] => [v, shown.curve[1][i]])}
					x={experiment.curve.x}
					y={experiment.curve.y}
					label="{experiment.curve.title}. {describe(shown)}"
					testid="curve-chart"
				/>
			</section>
		</div>

		<section class="card">
			<h3>Всички резултати</h3>
			<div class="table-wrap" use:rail>
				<table data-testid="results">
					<thead>
						<tr>
							<th scope="col" class="num">Ред</th>
							{#each vary as i (i)}
								<th scope="col" class="num">{heading(experiment.settings[i])}</th>
							{/each}
							{#each experiment.outputs as o (o.key)}<th scope="col" class="num">
									{o.label}
								</th>{/each}
						</tr>
					</thead>
					<tbody>
						{#each runs.slice(0, SHOWN) as r (r.row)}
							<tr>
								<th scope="row" class="num">{r.row}</th>
								{#each vary as i (i)}<td class="num">{number(r.in[i])}</td>{/each}
								{#each r.out as v, i (i)}<td class="num">{number(v)}</td>{/each}
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
			<p class="muted small">
				Показани са настройките, които се променят{runs.length > SHOWN
					? `, и първите ${SHOWN} реда`
					: ''}. Във файла за Excel е всичко.
			</p>
		</section>
	{/if}
{/if}

<style>
	.back {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		min-height: 44px;
		color: var(--muted);
		text-decoration: none;
		font-size: var(--text-sm);
	}
	.back :global(svg) {
		transform: scaleX(-1);
	}
	.head {
		display: grid;
		gap: var(--s-4);
	}
	.title {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) auto;
		gap: var(--s-3);
		align-items: center;
	}
	.icon {
		display: inline-grid;
		place-items: center;
		width: 44px;
		height: 44px;
		border-radius: var(--radius);
		background: var(--brand-soft);
		color: var(--brand-ink);
	}
	h2,
	h3,
	.title p {
		margin: 0;
	}
	h3 {
		margin-bottom: var(--s-3);
	}
	.actions,
	.picks {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-2) var(--s-3);
	}
	.picks {
		margin-bottom: var(--s-3);
	}
	.picks label {
		flex: 1 1 200px;
		min-width: 0;
	}
	.picks select {
		width: 100%;
	}
	.charts {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 420px), 1fr));
		gap: var(--s-4);
		margin: var(--s-4) 0;
	}
	.charts > section {
		min-width: 0;
	}
	.small {
		margin: var(--s-3) 0 0;
		font-size: var(--text-sm);
	}
	/* In capitals m would be M and nm NM: other units. */
	th {
		text-transform: none;
	}
	td {
		font-variant-numeric: tabular-nums;
	}
</style>
