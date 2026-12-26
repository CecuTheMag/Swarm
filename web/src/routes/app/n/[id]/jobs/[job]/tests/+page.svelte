<script lang="ts">
	import { rail } from '#lib/ui/rail.ts';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText, isMissing } from '#lib/api.ts';
	import { jobError } from '#lib/console/job-error.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { ENDED_TEXT, OUTCOME_TEXT } from '#lib/console/pytest.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';
	import type { PytestJobParams } from '#lib/protocol/PytestJobParams.ts';
	import type { PytestResult } from '#lib/protocol/PytestResult.ts';

	// Python tests (spec 0025): each task's solution and how its tests went, as two
	// agents agreed.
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
	// Every two seconds while it runs; a finished check no longer changes.
	$effect(() => {
		void load();
		const timer = setInterval(() => {
			if (!job || job.status === 'queued' || job.status === 'running') void load();
		}, 2000);
		return () => clearInterval(timer);
	});

	const params = $derived(job?.params as PytestJobParams | undefined);
	const result = $derived(
		job?.status === 'done' && job.result ? (job.result as unknown as PytestResult) : null
	);
	const running = $derived(job?.status === 'queued' || job?.status === 'running');
	const statusText: Record<string, string> = {
		queued: 'чака устройства',
		running: 'проверява се',
		done: 'готова',
		failed: 'неуспешна'
	};

	/** The task whose solution and tests are open. */
	let open = $state<string | null>(null);
	const sourceOf = (taskId: string) => params?.tasks.find((t) => t.id === taskId);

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
	<title>Тестове на Python · {network.view?.name} · Рояк</title>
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
	<section class="card head" data-testid="pytest" data-status={job.status}>
		<div class="title">
			<span class="icon"><Icon name="code" size={22} /></span>
			<div>
				<h2>Тестове на Python</h2>
				<p class="muted">
					{params.tasks.length}
					{params.tasks.length === 1 ? 'задача' : 'задачи'} · {job.units_done} от {job.units_total} проверени
					{#if result}· решени {result.solved}{/if}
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
				<ConfirmButton label="Спри" confirm="Да се спре ли проверката?" onconfirm={stop} />
			</div>
		{/if}
		{#if jobError(job)}<p class="notice bad">{jobError(job)}</p>{/if}
	</section>

	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

	{#if !result}
		<section class="card">
			<p class="muted">
				{running
					? 'Инсталираните програми Рояк пускат тестовете. Резултатът се показва, когато всяка задача е проверена от две.'
					: 'Няма резултат.'}
			</p>
		</section>
	{:else}
		<section class="card">
			<div class="table-wrap" use:rail>
				<table data-testid="pytest-tasks">
					<thead>
						<tr>
							<th scope="col">Задача</th>
							<th scope="col" class="num">Минават</th>
							<th scope="col">Резултат</th>
							<th scope="col"><span class="visually-hidden">Подробно</span></th>
						</tr>
					</thead>
					<tbody>
						{#each result.tasks as t (t.id)}
							<tr class:open={open === t.id} data-testid="pytest-task" data-solved={t.solved}>
								<td class="name mono">{t.id}</td>
								<td class="num">{t.passed} от {t.total}</td>
								<td>
									<span class="verdict" class:ok={t.solved} class:bad={!t.solved}>
										{t.solved ? 'решена' : 'не е решена'}
									</span>
									{#if ENDED_TEXT[t.ended]}<span class="muted"> · {ENDED_TEXT[t.ended]}</span>{/if}
								</td>
								<td>
									<button
										class="secondary sm"
										aria-expanded={open === t.id}
										onclick={() => (open = open === t.id ? null : t.id)}
										data-testid="show-task"
									>
										{open === t.id ? 'Скрий' : 'Покажи'}
									</button>
								</td>
							</tr>
							{#if open === t.id}
								<tr class="detail">
									<td colspan="4">
										<ul class="outcomes">
											{#each t.results as r (r.name)}
												<li>
													<span class="mono">{r.name}</span>
													<span
														class="verdict"
														class:ok={r.outcome === 'pass'}
														class:bad={r.outcome === 'fail' || r.outcome === 'error'}
													>
														{OUTCOME_TEXT[r.outcome] ?? r.outcome}
													</span>
													{#if r.message}<pre class="message" use:rail>{r.message}</pre>{/if}
												</li>
											{/each}
										</ul>
										{#if sourceOf(t.id)}
											<h4>Решение</h4>
											<pre class="source" use:rail>{sourceOf(t.id)?.solution}</pre>
											<h4>Тестове</h4>
											<pre class="source" use:rail>{sourceOf(t.id)?.tests}</pre>
										{/if}
									</td>
								</tr>
							{/if}
						{/each}
					</tbody>
				</table>
			</div>
		</section>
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
	h4 {
		margin: var(--s-3) 0 var(--s-2);
		font-size: var(--text-sm);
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
		white-space: nowrap;
	}
	.name {
		overflow-wrap: anywhere;
	}
	.verdict.ok {
		color: var(--ok);
	}
	.verdict.bad {
		color: var(--bad);
	}
	tr.open td {
		background: var(--brand-soft);
	}
	.detail td {
		padding-top: var(--s-2);
	}
	.outcomes {
		display: grid;
		gap: var(--s-2);
		margin: 0;
		padding: 0;
		list-style: none;
		font-size: var(--text-sm);
	}
	.outcomes li {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-2);
		align-items: baseline;
	}
	.message,
	.source {
		margin: 0;
		padding: var(--s-2) var(--s-3);
		overflow-x: auto;
		font-size: 13px;
		line-height: 1.45;
		background: var(--surface-2, var(--bg));
		border-radius: 8px;
	}
	.message {
		flex-basis: 100%;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
</style>
