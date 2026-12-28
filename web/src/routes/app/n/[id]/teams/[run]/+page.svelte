<script lang="ts">
	import { modelName } from '#lib/model-name.ts';
	import { rail } from '#lib/ui/rail.ts';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText, isMissing } from '#lib/api.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { OUTCOME_TEXT } from '#lib/console/pytest.ts';
	import {
		TEAM_PHASE_TEXT,
		TEAM_STATUS_TEXT,
		teamErrorText,
		teamFinished
	} from '#lib/console/teams.ts';
	import ReadyNote from '#lib/console/ReadyNote.svelte';
	import { teamReport } from '#lib/console/team-report.ts';
	import Took from '#lib/console/Took.svelte';
	import { DOCX_TYPE, writeDocx } from '#lib/files/docx.ts';
	import { saveFile } from '#lib/files/save.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { Effort } from '#lib/protocol/Effort.ts';
	import type { TeamRun } from '#lib/protocol/TeamRun.ts';

	// A team run (spec 0035): its phases as they happen, then who wrote and checked each
	// part, the whole module's tests and the module.
	const network = useNetwork();
	const id = $derived(page.params.id!);
	const runId = $derived(page.params.run!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);

	let run = $state<TeamRun | null>(null);
	let error = $state<string | null>(null);
	let missing = $state(false);

	const base = $derived(`/api/networks/${id}/teams/${runId}`);
	async function load() {
		try {
			run = await api<TeamRun>(base);
			error = null;
		} catch (e) {
			if (isMissing(e)) missing = true;
			else error = failureText(e);
		}
	}
	$effect(() => {
		void load();
		const timer = setInterval(() => {
			if (!run || !teamFinished(run)) void load();
		}, 2000);
		return () => clearInterval(timer);
	});

	async function stop() {
		try {
			run = await api<TeamRun>(`${base}/cancel`, { body: {} });
		} catch (e) {
			error = failureText(e);
		}
	}

	const result = $derived(run?.result ?? null);
	async function word() {
		if (!run) return;
		// The report is worth having without the times too.
		const effort = await api<Effort>(`${base}/effort`).catch(() => null);
		saveFile('report.docx', DOCX_TYPE, writeDocx(teamReport(run, effort, network.name)));
	}
	const waves = $derived.by(() => {
		const plan = run?.plan ?? [];
		const byName = new Map(result?.parts.map((p) => [p.name, p]) ?? []);
		return plan.map((p) => ({ part: p, done: byName.get(p.name) }));
	});
	const verdict = $derived.by(() => {
		if (!run) return '';
		if (run.status !== 'done') return TEAM_STATUS_TEXT[run.status];
		return result?.solved ? 'минава всички тестове' : 'не минава всички тестове';
	});
	let showModule = $state(true);
	const summary = $derived.by(() => {
		if (!run) return '';
		const bits = [modelName(run.model)];
		if (result) {
			bits.push(`${result.parts.length} части`, `${result.computers} компютъра`);
			bits.push(`${result.passed} от ${result.total} теста`);
			if (result.repaired) bits.push('поправен веднъж');
		}
		return bits.join(' · ');
	});
</script>

<svelte:head>
	<title>Екип · {network.name} · Рояк</title>
</svelte:head>

<a class="back" href={resolve('/app/n/[id]/teams', { id })}>
	<Icon name="arrow" size={14} /> Екипи
</a>

{#if missing}
	<div class="card">
		<h2>Работата не е намерена</h2>
		<p class="muted">Може да е от друга мрежа.</p>
	</div>
{:else if run}
	<section class="card head" data-testid="team" data-status={run.status}>
		<div class="title">
			<span class="icon"><Icon name="code" size={22} /></span>
			<div>
				<h2>{run.goal}</h2>
				<p class="muted">{summary}</p>
			</div>
			<span
				class="badge"
				class:live={!teamFinished(run)}
				class:ok={run.status === 'done' && result?.solved}
				class:bad={run.status === 'failed' || (run.status === 'done' && !result?.solved)}
			>
				{verdict}
			</span>
		</div>
		{#if result}
			<div class="actions">
				<button onclick={word} data-testid="team-word">Отчет за Word</button>
				<button
					class="secondary"
					data-testid="team-file"
					onclick={() => saveFile('solution.py', 'text/x-python', result.module)}
				>
					Изтегли solution.py
				</button>
			</div>
		{/if}
		{#if !teamFinished(run)}
			{#if run.steps.length > 0}
				<ReadyNote
					job={run.steps.at(-1)!.job_id}
					which="Трябват компютри с приложението на Рояк: един с модел за код и поне два, които пускат тестовете."
				/>
			{/if}
			{#if admin}
				<div class="actions">
					<ConfirmButton label="Спри" confirm="Да се спре ли работата?" onconfirm={stop} />
				</div>
			{/if}
		{/if}
		{#if teamErrorText(run.error)}<p class="notice bad">{teamErrorText(run.error)}</p>{/if}
	</section>

	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

	<section class="card">
		<h3>Стъпки</h3>
		{#if run.steps.length === 0}
			<p class="muted">Моделът започва плана.</p>
		{:else}
			<ol class="steps" data-testid="team-steps">
				{#each run.steps as s (s.job_id)}
					<li>
						<a href={resolve('/app/n/[id]/jobs/[job]', { id, job: s.job_id })}>
							{TEAM_PHASE_TEXT[s.phase] ?? s.phase}{#if s.wave}, вълна {s.wave}{/if}
						</a>
					</li>
				{/each}
			</ol>
		{/if}
	</section>

	{#if waves.length > 0}
		<section class="card">
			<h3>Части</h3>
			<div class="table-wrap" use:rail>
				<table data-testid="team-parts">
					<thead>
						<tr>
							<th scope="col">Част</th>
							<th scope="col">Използва</th>
							<th scope="col" class="num">Вълна</th>
							<th scope="col">Написа</th>
							<th scope="col">Провериха</th>
							<th scope="col" class="num">Проверки</th>
						</tr>
					</thead>
					<tbody>
						{#each waves as w (w.part.name)}
							<tr data-testid="team-part">
								<td>
									<span class="mono">{w.part.name}</span>
									{#if w.part.functions.join(',') !== w.part.name}
										<span class="fns mono muted">{w.part.functions.join(', ')}</span>
									{/if}
								</td>
								<td class="mono">{w.part.uses.join(', ') || '—'}</td>
								<td class="num">{w.done?.wave ?? '—'}</td>
								<td>{w.done?.written_by || '—'}</td>
								<td>{w.done?.checked_by.join(', ') || '—'}</td>
								<td class="num">
									{#if w.done}
										<span class="verdict" class:ok={w.done.passed === w.done.total}>
											{w.done.passed} от {w.done.total}
										</span>
										{#if w.done.rewritten}<span class="again muted">писана два пъти</span>{/if}
									{:else}—{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</section>
	{/if}

	{#if result}
		{#if result.failures.length > 0}
			<section class="card">
				<h3>Тестове на целия модул, които не минават</h3>
				<ul class="outcomes">
					{#each result.failures as f (f.name)}
						<li>
							<span class="mono">{f.name}</span>
							<span class="verdict bad">{OUTCOME_TEXT[f.outcome] ?? f.outcome}</span>
							{#if f.message}<pre class="message" use:rail>{f.message}</pre>{/if}
						</li>
					{/each}
				</ul>
			</section>
		{/if}
		<section class="card">
			<div class="module-head">
				<h3>Модулът</h3>
				<button
					class="secondary sm"
					aria-expanded={showModule}
					onclick={() => (showModule = !showModule)}
				>
					{showModule ? 'Скрий' : 'Покажи'}
				</button>
			</div>
			{#if showModule}<pre
					class="source"
					use:rail
					data-testid="team-module">{result.module}</pre>{/if}
		</section>
	{/if}
	<Took of={base} />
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
		overflow-wrap: anywhere;
	}
	h3 {
		margin: 0 0 var(--s-3);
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
		flex-wrap: wrap;
		gap: var(--s-2);
	}
	.steps {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(14rem, 1fr));
		gap: var(--s-2) var(--s-4);
		margin: 0;
		padding: 0;
		list-style: none;
		counter-reset: step;
	}
	.steps li {
		counter-increment: step;
	}
	.steps li::before {
		content: counter(step) '.';
		display: inline-block;
		min-width: 2.2em;
		color: var(--muted, inherit);
		font-variant-numeric: tabular-nums;
	}
	.num {
		text-align: right;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.fns,
	.again {
		display: block;
		font-size: var(--text-sm);
	}
	.verdict.ok {
		color: var(--ok);
	}
	.verdict.bad {
		color: var(--bad);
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
	.module-head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
	}
	.module-head h3 {
		margin: 0;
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
	.source {
		margin-top: var(--s-3);
	}
	.message {
		flex-basis: 100%;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
</style>
