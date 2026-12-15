<script lang="ts">
	import { onMount } from 'svelte';
	import Icon from '$web/lib/ui/Icon.svelte';
	import type { JobSummary } from '$web/lib/protocol/JobSummary';
	import type { AiResult } from '$web/lib/protocol/AiResult';
	import type { NnResult } from '$web/lib/protocol/NnResult';
	import type { CodeResult } from '$web/lib/protocol/CodeResult';
	import type { PytestResult } from '$web/lib/protocol/PytestResult';
	import { parsePrompts } from '$web/lib/console/ai';
	import { parseCodeTasks, EXAMPLE_TEXT as CODE_EXAMPLE } from '$web/lib/console/code';
	import { parseTasks, EXAMPLE_TEXT as PY_EXAMPLE } from '$web/lib/console/pytest';
	import { account } from '../lib/account.svelte';
	import { api, reason } from '../lib/api';
	import {
		type Form,
		type Kind,
		KINDS,
		SITE_KINDS,
		STATUS,
		aiModels,
		codeModels,
		jobBody,
		jobName,
		summary
	} from '../lib/jobs';
	import { when } from '../lib/view';

	let { go }: { go: (screen: 'account') => void } = $props();

	const net = $derived(account.chosen);
	let jobs = $state<JobSummary[] | null>(null);
	let open = $state<string | null>(null);
	let creating = $state(false);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let images = $state<Record<string, string>>({});

	let form = $state<Form>({
		kind: 'pi',
		size: 'normal',
		seed: 42,
		prompts: '',
		system: 'Отговаряй кратко и ясно.',
		model: '',
		tasks: ''
	});

	async function load() {
		if (!net) return;
		try {
			const all = await api.get<JobSummary[]>(`/api/networks/${net.id}/jobs`);
			// The agent's conversation turns are jobs too; they belong to its own screen.
			jobs = all.filter((j) => j.template !== 'chat');
			error = null;
		} catch (e) {
			error = reason(e);
		}
	}

	onMount(() => {
		let timer: ReturnType<typeof setTimeout>;
		const tick = async () => {
			if (!document.hidden) await load();
			timer = setTimeout(tick, 2000);
		};
		tick();
		return () => clearTimeout(timer);
	});

	$effect(() => {
		// Another network chosen: its jobs.
		void net?.id;
		jobs = null;
		open = null;
		load();
	});

	// Pictures of finished renders, once each.
	$effect(() => {
		for (const j of jobs ?? []) {
			if (j.template === 'pt' && j.status === 'done' && !(j.id in images) && net) {
				images[j.id] = '';
				api.image(`/api/networks/${net.id}/jobs/${j.id}/image.png`).then(
					(src) => (images[j.id] = src),
					() => delete images[j.id]
				);
			}
		}
	});

	async function start(e: SubmitEvent) {
		e.preventDefault();
		if (!net) return;
		busy = true;
		error = null;
		try {
			const body = jobBody($state.snapshot(form), net.public, {
				prompts: parsePrompts,
				code: parseCodeTasks,
				pytest: parseTasks
			});
			const job = await api.send<JobSummary>('POST', `/api/networks/${net.id}/jobs`, body);
			creating = false;
			open = job.id;
			form.seed = Math.floor(Math.random() * 1e6);
			await load();
		} catch (err) {
			error = err instanceof Error ? err.message : reason(err);
		} finally {
			busy = false;
		}
	}

	async function cancel(job: JobSummary) {
		if (!net) return;
		try {
			await api.send('POST', `/api/networks/${net.id}/jobs/${job.id}/cancel`);
			await load();
		} catch (e) {
			error = reason(e);
		}
	}

	/** Code and Python tests start from the console's example, until the person types. */
	function pick(k: Kind) {
		form.kind = k;
		const example = k === 'code' ? CODE_EXAMPLE : k === 'pytest' ? PY_EXAMPLE : null;
		if (example && (!form.tasks.trim() || form.tasks === CODE_EXAMPLE || form.tasks === PY_EXAMPLE))
			form.tasks = example;
	}

	const pct = (j: JobSummary) =>
		j.units_total ? Math.round((100 * j.units_done) / j.units_total) : 0;
</script>

<header class="head">
	<div>
		<h1>Задачи</h1>
		{#if net}<p class="muted">{net.name}</p>{/if}
	</div>
	{#if net && account.canAct}
		<button class={creating ? 'secondary' : ''} onclick={() => (creating = !creating)}>
			<Icon name={creating ? 'close' : 'bolt'} size={16} />{creating ? 'Затвори' : 'Нова задача'}
		</button>
	{/if}
</header>

{#if !account.session}
	<div class="empty">
		<p>Задачите са на мрежата на вашето училище или екип. Влезте с профила си от сайта.</p>
		<button onclick={() => go('account')}>Вход</button>
	</div>
{:else if !net}
	<p class="muted">Нямате мрежа.</p>
{:else}
	{#if !account.canAct}
		<p class="notice"><Icon name="info" size={18} />Наблюдател сте в тази мрежа: виждате задачите, но не пускате и не спирате.</p>
	{/if}

	{#if creating}
		<form class="new" onsubmit={start}>
			<div class="kinds" role="radiogroup" aria-label="Вид задача">
				{#each KINDS as k (k.id)}
					<button
						type="button"
						role="radio"
						aria-checked={form.kind === k.id}
						class="plain kind"
						onclick={() => pick(k.id)}
					>
						<b>{k.name}</b>
						<span>{k.what}</span>
					</button>
				{/each}
			</div>

			{#if form.kind === 'pi' || form.kind === 'pt' || form.kind === 'nn'}
				<div class="field">
					<span class="label" id="size-l">Размер</span>
					<div class="segmented" role="radiogroup" aria-labelledby="size-l">
						{#each [['small', 'Малка'], ['normal', 'Нормална'], ['large', 'Голяма']] as [v, l] (v)}
							<button
								type="button"
								role="radio"
								aria-checked={form.size === v}
								onclick={() => (form.size = v as Form['size'])}>{l}</button
							>
						{/each}
					</div>
				</div>
			{:else if form.kind === 'ai'}
				<label class="wide">
					Въпроси, по един на ред
					<textarea bind:value={form.prompts} rows="5" placeholder="Какво е фотосинтеза?&#10;Кой е написал „Под игото“?"></textarea>
				</label>
				<div class="pair">
					<label>
						Модел
						<select bind:value={form.model}>
							{#each aiModels as m (m.id)}<option value={m.id}>{m.name ?? m.id}</option>{/each}
						</select>
					</label>
					<label class="grow">
						Указание към модела
						<input type="text" bind:value={form.system} />
					</label>
				</div>
			{:else}
				<label class="wide">
					Задачи (JSON Lines, както в конзолата)
					<textarea class="mono" bind:value={form.tasks} rows="8" spellcheck="false"></textarea>
				</label>
				{#if form.kind === 'code'}
					<label>
						Модел
						<select bind:value={form.model}>
							{#each codeModels as m (m.id)}<option value={m.id}>{m.name ?? m.id}</option>{/each}
						</select>
					</label>
				{/if}
			{/if}

			{#if error}<p class="notice bad" role="alert"><Icon name="alert" size={18} />{error}</p>{/if}
			<div class="submit">
				<button type="submit" disabled={busy}>{busy ? 'Пуска…' : 'Пусни задачата'}</button>
				<span class="small muted">
					В сайта има още: {SITE_KINDS.map((k) => `${k.name.toLowerCase()} (${k.why})`).join(', ')}
					(<button
						type="button"
						class="plain link"
						onclick={() => account.session && api.openPage(`${account.session.server}/app/n/${net.id}/jobs`)}
						>отвори</button
					>).
				</span>
			</div>
		</form>
	{/if}

	{#if jobs === null}
		<div class="skeleton" aria-busy="true"></div>
	{:else if jobs.length === 0}
		<div class="empty">
			<p>В тази мрежа още няма задачи.{account.canAct ? ' Пуснете първата с „Нова задача“.' : ''}</p>
		</div>
	{:else}
		<ul class="list">
			{#each jobs as j (j.id)}
				{@const line = summary(j)}
				<li class:open={open === j.id}>
					<button class="plain row" onclick={() => (open = open === j.id ? null : j.id)} aria-expanded={open === j.id}>
						<span class="name"><b>{jobName(j)}</b><span class="muted small">{when(j.created_at * 1000)}</span></span>
						<span class="state {j.status}">
							{#if j.status === 'running' || j.status === 'queued'}
								<span class="bar" style:--p="{pct(j)}%"><i></i></span>
								<span class="tnum small">{pct(j)} %</span>
							{:else}
								<span class="small">{STATUS[j.status]}</span>
							{/if}
						</span>
					</button>
					{#if open === j.id}
						<div class="detail">
							{#if line}<p>{line}</p>{/if}
							<p class="small muted tnum">
								{j.units_done} от {j.units_total} части · по {j.quorum} съгласни резултата на част
							</p>
							{#if j.template === 'pt' && images[j.id]}
								<img src={images[j.id]} alt="Изображението на задачата" />
							{:else if j.template === 'ai' && j.result}
								<ol class="answers">
									{#each (j.result as unknown as AiResult).answers as a, i (i)}
										<li>
											<b>{((j.params as { prompts?: string[] }).prompts ?? [])[i]}</b>
											<p class="selectable">{a.text}</p>
										</li>
									{/each}
								</ol>
							{:else if j.template === 'nn' && j.result}
								<table>
									<thead><tr><th>Неврони</th><th>Слоеве</th><th>Скорост</th><th>Партида</th><th class="r">Точност</th></tr></thead>
									<tbody>
										{#each (j.result as unknown as NnResult).rows.slice(0, 5) as r (r.config)}
											<tr><td>{r.hidden}</td><td>{r.layers}</td><td>{r.learning_rate}</td><td>{r.batch}</td><td class="r tnum">{(r.accuracy * 100).toFixed(1)} %</td></tr>
										{/each}
									</tbody>
								</table>
							{:else if j.template === 'code' && j.result}
								<ul class="tasks">
									{#each (j.result as unknown as CodeResult).tasks as t (t.id)}
										<li><span class="mono small">{t.id}</span><span class="tnum small">{t.visible_passed}/{t.visible_total} теста</span></li>
									{/each}
								</ul>
							{:else if j.template === 'pytest' && j.result}
								<ul class="tasks">
									{#each (j.result as unknown as PytestResult).tasks as t (t.id)}
										<li><span class="mono small">{t.id}</span><span class="tnum small" class:okc={t.solved}>{t.passed}/{t.total}</span></li>
									{/each}
								</ul>
							{/if}
							<div class="detail-actions">
								{#if account.canAct && (j.status === 'running' || j.status === 'queued')}
									<button class="sm secondary" onclick={() => cancel(j)}>Спри задачата</button>
								{/if}
								<button
									class="sm ghost"
									onclick={() => account.session && api.openPage(`${account.session.server}/app/n/${net.id}/jobs/${j.id}`)}
									><Icon name="globe" size={14} />В сайта</button
								>
							</div>
						</div>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
{/if}

<style>
	.head {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: 16px;
		margin-bottom: 24px;
	}

	.head h1 + p {
		margin-top: 4px;
	}

	.notice {
		margin-bottom: 20px;
	}

	.new {
		display: grid;
		gap: 18px;
		padding: 20px;
		margin-bottom: 28px;
		border-radius: var(--radius-lg);
		background: var(--bg-elevated);
		border: 1px solid var(--border);
		box-shadow:
			inset 0 1px 0 var(--glass-highlight),
			var(--shadow-sm);
	}

	.kinds {
		display: grid;
		grid-template-columns: repeat(3, 1fr);
		gap: 8px;
	}

	.kind {
		display: grid;
		gap: 2px;
		align-content: start;
		padding: 10px 12px;
		border-radius: var(--radius-sm);
		border: 1px solid var(--border);
		text-align: left;
		transition:
			border-color var(--fast) var(--ease),
			background-color var(--fast) var(--ease);
	}

	.kind:hover {
		background: var(--fill);
	}

	.kind[aria-checked='true'] {
		border-color: color-mix(in srgb, var(--brand) 70%, transparent);
		background: var(--brand-soft);
	}

	.kind b {
		font-weight: 600;
		font-size: var(--ui-body);
	}

	.kind span {
		font-size: var(--ui-small);
		color: var(--muted);
		line-height: 1.35;
	}

	.field {
		display: flex;
		align-items: center;
		gap: 12px;
	}

	.label {
		font-size: var(--ui-small);
		font-weight: 560;
		color: var(--muted);
	}

	.wide textarea {
		width: 100%;
	}

	textarea {
		font: inherit;
		font-size: var(--ui-body);
		color: var(--text);
		background: var(--bg);
		border: 1px solid var(--border-strong);
		border-radius: var(--radius-sm);
		padding: 10px 12px;
		resize: vertical;
	}

	textarea.mono {
		font-family: var(--font-mono);
		font-size: 0.8125rem;
	}

	textarea:focus {
		outline: none;
		border-color: color-mix(in srgb, var(--brand) 70%, var(--border-strong));
		box-shadow: 0 0 0 4px var(--brand-soft);
	}

	.pair {
		display: flex;
		gap: 12px;
	}

	.grow {
		flex: 1;
	}

	.grow input {
		width: 100%;
	}

	.submit {
		display: flex;
		align-items: center;
		gap: 16px;
		flex-wrap: wrap;
	}

	.link {
		color: var(--brand-ink);
		text-decoration: underline;
		text-underline-offset: 3px;
	}

	.list {
		list-style: none;
		padding: 0;
		margin: 0;
	}

	.list > li {
		border-bottom: 1px solid var(--border);
	}

	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		width: 100%;
		padding: 12px 4px;
		text-align: left;
	}

	.row:hover {
		background: var(--fill);
	}

	.name {
		display: flex;
		align-items: baseline;
		gap: 12px;
	}

	.name b {
		font-weight: 560;
	}

	.state {
		display: flex;
		align-items: center;
		gap: 10px;
		color: var(--muted);
	}

	.state.done {
		color: var(--ok);
	}

	.state.failed {
		color: var(--bad);
	}

	.bar {
		width: 120px;
		height: 6px;
		border-radius: 3px;
		background: var(--fill-strong);
		overflow: hidden;
	}

	.bar i {
		display: block;
		height: 100%;
		width: var(--p);
		background: var(--brand);
		border-radius: inherit;
		transition: width var(--base) var(--ease);
	}

	.detail {
		display: grid;
		gap: 10px;
		padding: 4px 4px 18px;
	}

	.detail img {
		max-width: 100%;
		border-radius: var(--radius);
		border: 1px solid var(--border);
	}

	.answers {
		margin: 0;
		padding-left: 20px;
		display: grid;
		gap: 10px;
	}

	.answers p {
		color: var(--muted);
		white-space: pre-wrap;
	}

	table {
		border-collapse: collapse;
		font-size: var(--ui-small);
	}

	th,
	td {
		padding: 6px 16px 6px 0;
		text-align: left;
		border-bottom: 1px solid var(--border);
	}

	th {
		color: var(--faint);
		font-weight: 560;
		font-family: var(--font);
		text-transform: none;
		letter-spacing: 0;
	}

	.r {
		text-align: right;
	}

	.tasks {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 4px;
		max-width: 420px;
	}

	.tasks li {
		display: flex;
		justify-content: space-between;
	}

	.okc {
		color: var(--ok);
	}

	.detail-actions {
		display: flex;
		gap: 8px;
	}

	.empty {
		display: grid;
		gap: 14px;
		justify-items: start;
		padding: 24px 0;
		color: var(--muted);
		max-width: 56ch;
	}

	.skeleton {
		height: 200px;
		border-radius: var(--radius);
		background: var(--fill);
	}
</style>
