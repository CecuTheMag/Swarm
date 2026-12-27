<script lang="ts">
	import { rail } from '#lib/ui/rail.ts';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText, isMissing } from '#lib/api.ts';
	import { jobError } from '#lib/console/job-error.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { alignmentBlocks } from '#lib/sw.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';
	import type { SwAlignment } from '#lib/protocol/SwAlignment.ts';
	import type { SwResult } from '#lib/protocol/SwResult.ts';
	import type { SwStoredParams } from '#lib/protocol/SwStoredParams.ts';

	// A sequence search (spec 0024): each query's closest sequences in the database, and
	// how one of them lines up with the query, computed when it is opened.
	const network = useNetwork();
	const id = $derived(page.params.id!);
	const jobId = $derived(page.params.job!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);

	let job = $state<JobSummary | null>(null);
	let error = $state<string | null>(null);
	let missing = $state(false);

	const base = $derived(`/api/networks/${id}/jobs/${jobId}`);
	async function load() {
		try {
			job = await api<JobSummary>(base);
			error = null;
		} catch (e) {
			if (isMissing(e)) missing = true;
			else error = failureText(e);
		}
	}
	// Every two seconds while it runs; a finished search no longer changes.
	$effect(() => {
		void load();
		const timer = setInterval(() => {
			if (!job || job.status === 'queued' || job.status === 'running') void load();
		}, 2000);
		return () => clearInterval(timer);
	});

	const params = $derived(job?.params as SwStoredParams | undefined);
	const result = $derived(
		job?.status === 'done' && job.result ? (job.result as unknown as SwResult) : null
	);
	const running = $derived(job?.status === 'queued' || job?.status === 'running');
	const statusText: Record<string, string> = {
		queued: 'чака устройства',
		running: 'сравнява се',
		done: 'готова',
		failed: 'неуспешна'
	};
	const kind = $derived(params?.alphabet === 'dna' ? 'ДНК' : 'белтъци');

	/** The alignment open, by query and rank. */
	let open = $state<{ query: number; hit: number } | null>(null);
	let alignment = $state<SwAlignment | null>(null);
	let aligning = $state(false);
	async function show(query: number, hit: number) {
		if (open?.query === query && open.hit === hit) {
			open = null;
			return;
		}
		open = { query, hit };
		alignment = null;
		aligning = true;
		try {
			alignment = await api<SwAlignment>(`${base}/alignment?query=${query}&hit=${hit}`);
		} catch (e) {
			error = failureText(e);
			open = null;
		} finally {
			aligning = false;
		}
	}
	const pct = (part: number, whole: number) =>
		whole > 0 ? `${Math.round((100 * part) / whole)} %` : '—';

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
	<title>Последователности · {network.name} · Рояк</title>
</svelte:head>

<a class="back" href={resolve('/app/n/[id]/jobs', { id })}>
	<Icon name="arrow" size={14} /> Задачи
</a>

{#if missing}
	<div class="card">
		<h2>Задачата не е намерена</h2>
		<p class="muted">Може да е изтрита или да е от друга мрежа.</p>
	</div>
{:else if job && params}
	<section class="card head" data-testid="alignment" data-status={job.status}>
		<div class="title">
			<span class="icon"><Icon name="dna" size={22} /></span>
			<div>
				<h2>Търсене в последователности · {kind}</h2>
				<p class="muted">
					{params.queries.length}
					{params.queries.length === 1 ? 'търсена' : 'търсени'} в база от {params.sequences.toLocaleString(
						'bg'
					)} последователности ({params.letters.toLocaleString('bg-BG')} букви) · {job.units_done} от
					{job.units_total}
					части
				</p>
			</div>
			<span
				class="badge"
				class:live={job.status === 'running'}
				class:ok={job.status === 'done'}
				class:bad={job.status === 'failed'}
			>
				{job.error === 'cancelled' ? 'спряна' : statusText[job.status]}
			</span>
		</div>
		<div class="progress" aria-hidden="true">
			<div style:width="{(100 * job.units_done) / Math.max(job.units_total, 1)}%"></div>
		</div>
		{#if admin && running}
			<div class="actions">
				<ConfirmButton label="Спри" confirm="Да се спре ли търсенето?" onconfirm={stop} />
			</div>
		{/if}
		{#if jobError(job)}<p class="notice bad">{jobError(job)}</p>{/if}
	</section>

	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

	{#if !result}
		<section class="card">
			<p class="muted">
				{running
					? 'Устройствата сравняват. Попаденията се показват, когато всички части са проверени.'
					: 'Няма резултат.'}
			</p>
		</section>
	{:else}
		{#each result.queries as q, qi (qi)}
			<section class="card" data-testid="query-hits">
				<h3>{q.name} <span class="muted">· {q.length} букви</span></h3>
				{#if q.hits.length === 0}
					<p class="muted">Нищо в базата не прилича на нея.</p>
				{:else}
					<div class="table-wrap" use:rail>
						<table>
							<thead>
								<tr>
									<th scope="col">№</th>
									<th scope="col">Последователност</th>
									<th scope="col" class="num">Дължина</th>
									<th scope="col" class="num">Оценка</th>
									<th scope="col"><span class="visually-hidden">Подравняване</span></th>
								</tr>
							</thead>
							<tbody>
								{#each q.hits as h, hi (h.target)}
									<tr class:open={open?.query === qi && open.hit === hi}>
										<td class="num">{hi + 1}</td>
										<td class="name">{h.name}</td>
										<td class="num">{h.length.toLocaleString('bg-BG')}</td>
										<td class="num">{h.score}</td>
										<td>
											<button
												class="secondary sm"
												aria-expanded={open?.query === qi && open.hit === hi}
												onclick={() => show(qi, hi)}
												data-testid="show-alignment"
											>
												{open?.query === qi && open.hit === hi ? 'Скрий' : 'Подравняване'}
											</button>
										</td>
									</tr>
									{#if open?.query === qi && open.hit === hi}
										<tr class="detail">
											<td colspan="5">
												{#if aligning}
													<p class="muted">Подрежда се…</p>
												{:else if alignment}
													{#if alignment.columns > 0}
														<p class="muted stats" data-testid="alignment-stats">
															Оценка {alignment.score} · еднакви {alignment.identities} от {alignment.columns}
															({pct(alignment.identities, alignment.columns)}) · сходни {alignment.positives}
															({pct(alignment.positives, alignment.columns)}) · пропуски {alignment.gaps}
														</p>
														<pre
															class="rows"
															data-testid="alignment-rows">{#each alignmentBlocks(alignment) as b, bi (bi)}{`Търсена ${String(b.queryStart).padStart(6)} ${b.query} ${b.queryEnd}\n                ${b.middle}\nБаза    ${String(b.targetStart).padStart(6)} ${b.target} ${b.targetEnd}\n\n`}{/each}</pre>
													{:else}
														<p class="muted">
															Двойката е твърде голяма, за да се покаже подравняването: оценка {alignment.score},
															свършва при буква {alignment.query_end} от търсената и {alignment.target_end}
															от последователността в базата.
														</p>
													{/if}
												{/if}
											</td>
										</tr>
									{/if}
								{/each}
							</tbody>
						</table>
					</div>
				{/if}
			</section>
		{/each}
	{/if}
{/if}

<style>
	section + section {
		margin-top: var(--s-4);
	}
	.back {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		margin-bottom: var(--s-3);
		font-size: var(--text-sm);
		text-decoration: none;
	}
	.back :global(svg) {
		transform: rotate(180deg);
	}
	h2 {
		margin: 0;
		font-size: var(--text-lg);
	}
	h3 {
		margin: 0 0 var(--s-3);
		font-size: var(--text-md);
		overflow-wrap: anywhere;
	}
	.head {
		display: grid;
		gap: var(--s-3);
	}
	.title {
		display: flex;
		align-items: center;
		gap: var(--s-3);
		flex-wrap: wrap;
	}
	.title > div {
		flex: 1;
		min-width: 0;
	}
	.title p {
		margin: 2px 0 0;
		font-size: var(--text-sm);
	}
	.icon {
		display: grid;
		place-items: center;
		width: 44px;
		height: 44px;
		border-radius: 12px;
		background: var(--brand-soft);
		color: var(--brand-ink);
	}
	.actions {
		display: flex;
		gap: var(--s-2);
	}
	.num {
		text-align: right;
		font-variant-numeric: tabular-nums;
	}
	.name {
		overflow-wrap: anywhere;
	}
	tr.open td {
		background: var(--brand-soft);
	}
	.detail td {
		padding-top: 0;
	}
	.stats {
		margin: var(--s-2) 0;
		font-size: var(--text-sm);
	}
	.rows {
		margin: 0;
		padding: var(--s-3);
		overflow-x: auto;
		font-size: 13px;
		line-height: 1.45;
		background: var(--surface-2, var(--bg));
		border-radius: 8px;
	}
</style>
