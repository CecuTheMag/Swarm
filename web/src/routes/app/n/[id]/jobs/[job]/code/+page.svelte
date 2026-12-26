<script lang="ts">
	import { rail } from '#lib/ui/rail.ts';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText, isMissing } from '#lib/api.ts';
	import { jobError } from '#lib/console/job-error.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { ENDED_TEXT, OUTCOME_TEXT } from '#lib/console/pytest.ts';
	import { codeCatalogText } from '#lib/templates.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { CodeCatalog } from '#lib/protocol/CodeCatalog.ts';
	import type { CodeJobParams } from '#lib/protocol/CodeJobParams.ts';
	import type { CodeResult } from '#lib/protocol/CodeResult.ts';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';
	import type { PytestResult } from '#lib/protocol/PytestResult.ts';

	// Code written by a model (spec 0025): each task's solution as its writer left it, and
	// how it did in the checks, hidden tests included.
	const network = useNetwork();
	const id = $derived(page.params.id!);
	const jobId = $derived(page.params.job!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);
	const models = (JSON.parse(codeCatalogText) as CodeCatalog).models;

	let job = $state<JobSummary | null>(null);
	let check = $state<JobSummary | null>(null);
	let error = $state<string | null>(null);
	let missing = $state(false);
	let checkGone = $state(false);

	const base = $derived(`/api/networks/${id}/jobs/${jobId}`);
	const unfinished = (j: JobSummary | null) =>
		!j || j.status === 'queued' || j.status === 'running';
	async function load() {
		try {
			job = await api<JobSummary>(base);
			const checkId = (job.result as unknown as CodeResult | null)?.check_job;
			if (checkId && !checkGone) {
				try {
					check = await api<JobSummary>(`/api/networks/${id}/jobs/${checkId}`);
				} catch (e) {
					// Its tests' job was deleted (spec 0038); the solutions are still here.
					if (!isMissing(e)) throw e;
					checkGone = true;
				}
			}
			error = null;
		} catch (e) {
			if (isMissing(e)) missing = true;
			else error = failureText(e);
		}
	}
	// Every two seconds until the writes and their checks are done.
	$effect(() => {
		void load();
		const timer = setInterval(() => {
			if (unfinished(job) || (job?.status === 'done' && !checkGone && unfinished(check)))
				void load();
		}, 2000);
		return () => clearInterval(timer);
	});

	const params = $derived(job?.params as CodeJobParams | undefined);
	const written = $derived(
		job?.status === 'done' && job.result ? (job.result as unknown as CodeResult) : null
	);
	const checked = $derived(
		check?.status === 'done' && check.result ? (check.result as unknown as PytestResult) : null
	);
	const model = $derived(models.find((m) => m.id === params?.model));
	const phase = $derived.by(() => {
		if (!job) return '';
		if (job.error === 'cancelled' || check?.error === 'cancelled') return 'спряна';
		if (job.status === 'failed' || check?.status === 'failed') return 'неуспешна';
		if (job.status !== 'done') return job.status === 'queued' ? 'чака модел' : 'пише се';
		return checked || checkGone ? 'готова' : 'проверява се';
	});
	const firstRound = $derived(written ? written.tasks.filter((t) => t.rounds === 1).length : 0);

	let open = $state<string | null>(null);
	const checkOf = (taskId: string) => checked?.tasks.find((t) => t.id === taskId);

	async function stop() {
		try {
			await api(`${base}/cancel`, { body: {} });
			if (check && unfinished(check)) {
				await api(`/api/networks/${id}/jobs/${check.id}/cancel`, { body: {} });
			}
			await load();
		} catch (e) {
			error = failureText(e);
		}
	}
</script>

<svelte:head>
	<title>Код с ИИ · {network.view?.name} · Рояк</title>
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
	<section class="card head" data-testid="code" data-phase={phase}>
		<div class="title">
			<span class="icon"><Icon name="code" size={22} /></span>
			<div>
				<h2>Код с ИИ · {model?.name ?? params.model}</h2>
				<p class="muted">
					{params.tasks.length}
					{params.tasks.length === 1 ? 'задача' : 'задачи'} · написани {job.units_done} от {job.units_total}
					{#if check}· проверени {check.units_done} от {check.units_total}{/if}
					{#if checked}· решени {checked.solved}{/if}
				</p>
			</div>
			<span
				class="badge"
				class:live={phase === 'пише се' || phase === 'проверява се'}
				class:ok={phase === 'готова'}
				class:bad={phase === 'неуспешна'}
			>
				{phase}
			</span>
		</div>
		<div class="progress" aria-hidden="true">
			<div
				style:width="{(100 * (job.units_done + (check?.units_done ?? 0))) /
					Math.max(2 * job.units_total, 1)}%"
			></div>
		</div>
		{#if admin && (unfinished(job) || (check && unfinished(check)))}
			<div class="actions">
				<ConfirmButton label="Спри" confirm="Да се спре ли задачата?" onconfirm={stop} />
			</div>
		{/if}
		{#if jobError(job)}<p class="notice bad">{jobError(job)}</p>{/if}
		{#if check && jobError(check)}<p class="notice bad">{jobError(check)}</p>{/if}
	</section>

	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

	{#if !written}
		<section class="card">
			<p class="muted">
				{unfinished(job)
					? 'Програмите Рояк с модела пишат решенията. Те се показват, когато всички са написани.'
					: 'Няма резултат.'}
			</p>
		</section>
	{:else}
		{#if checked}
			<section class="card summary" data-testid="code-summary">
				<p>
					<strong>{checked.solved} от {written.tasks.length}</strong> решени при проверката · {firstRound}
					написани от първия опит · {written.tasks
						.reduce((sum, t) => sum + t.tokens, 0)
						.toLocaleString('bg')} токена, написани от модела
				</p>
			</section>
		{/if}
		<section class="card">
			<div class="table-wrap" use:rail>
				<table data-testid="code-tasks">
					<thead>
						<tr>
							<th scope="col">Задача</th>
							<th scope="col" class="num">Опити</th>
							<th scope="col" class="num">Видими</th>
							<th scope="col" class="num">Проверка</th>
							<th scope="col">Резултат</th>
							<th scope="col"><span class="visually-hidden">Подробно</span></th>
						</tr>
					</thead>
					<tbody>
						{#each written.tasks as t (t.id)}
							{@const c = checkOf(t.id)}
							<tr class:open={open === t.id} data-testid="code-task" data-solved={c?.solved}>
								<td class="name mono">{t.id}</td>
								<td class="num">{t.rounds}</td>
								<td class="num">{t.visible_passed} от {t.visible_total}</td>
								<td class="num">{c ? `${c.passed} от ${c.total}` : '—'}</td>
								<td>
									{#if c}
										<span class="verdict" class:ok={c.solved} class:bad={!c.solved}>
											{c.solved ? 'решена' : 'не е решена'}
										</span>
										{#if ENDED_TEXT[c.ended]}<span class="muted">
												· {ENDED_TEXT[c.ended]}
											</span>{/if}
									{:else}
										<span class="muted">проверява се</span>
									{/if}
								</td>
								<td>
									<button
										class="secondary sm"
										aria-expanded={open === t.id}
										onclick={() => (open = open === t.id ? null : t.id)}
										data-testid="show-code"
									>
										{open === t.id ? 'Скрий' : 'Покажи'}
									</button>
								</td>
							</tr>
							{#if open === t.id}
								<tr class="detail">
									<td colspan="6">
										<h4>Условие</h4>
										<p class="statement">
											{params.tasks.find((p) => p.id === t.id)?.statement}
										</p>
										<h4>Решение на модела</h4>
										<pre class="source" use:rail>{t.solution}</pre>
										{#if c}
											<h4>Проверка (видими и скрити тестове)</h4>
											<ul class="outcomes">
												{#each c.results as r (r.name)}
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
	.summary p {
		margin: 0;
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
	.statement {
		margin: 0;
		max-width: 70ch;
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
