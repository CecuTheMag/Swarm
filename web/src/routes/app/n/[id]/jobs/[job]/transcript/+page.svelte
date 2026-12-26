<script lang="ts">
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText, isMissing } from '#lib/api.ts';
	import { jobError } from '#lib/console/job-error.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import {
		clock,
		LANGUAGE_TEXT,
		transcriptDocx,
		transcriptSrt,
		transcriptText
	} from '#lib/console/speech.ts';
	import { DOCX_TYPE } from '#lib/files/docx.ts';
	import { saveFile } from '#lib/files/save.ts';
	import ReadyNote from '#lib/console/ReadyNote.svelte';
	import TellMe from '#lib/console/TellMe.svelte';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { AsrJobParams } from '#lib/protocol/AsrJobParams.ts';
	import type { JobOutputs } from '#lib/protocol/JobOutputs.ts';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';

	// A recording's transcript (spec 0036), filling in as the network's computers hear its
	// pieces.
	const network = useNetwork();
	const id = $derived(page.params.id!);
	const jobId = $derived(page.params.job!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);

	let job = $state<JobSummary | null>(null);
	let texts = $state<(string | null)[]>([]);
	let error = $state<string | null>(null);
	let missing = $state(false);

	const base = $derived(`/api/networks/${id}/jobs/${jobId}`);
	async function load() {
		try {
			const [j, o] = await Promise.all([api<JobSummary>(base), api<JobOutputs>(`${base}/outputs`)]);
			job = j;
			texts = o.outputs;
			error = null;
		} catch (e) {
			if (isMissing(e)) missing = true;
			else error = failureText(e);
		}
	}
	const running = $derived(job?.status === 'queued' || job?.status === 'running');
	$effect(() => {
		void load();
		const timer = setInterval(() => {
			if (!job || job.status === 'queued' || job.status === 'running') void load();
		}, 2000);
		return () => clearInterval(timer);
	});

	const params = $derived(job?.params as AsrJobParams | undefined);
	const said = $derived(
		(params?.chunks ?? []).map((chunk, i) => ({ chunk, text: texts[i] ?? null }))
	);
	const heard = $derived(said.filter((s) => s.text !== null).length);
	const length = $derived.by(() => {
		const last = params?.chunks.at(-1);
		return last ? clock(last.start_ms + last.ms) : '';
	});
	const statusText: Record<string, string> = {
		queued: 'чака компютри',
		running: 'преписва се',
		done: 'готов',
		failed: 'неуспешен'
	};

	async function stop() {
		try {
			await api(`${base}/cancel`, { body: {} });
			await load();
		} catch (e) {
			error = failureText(e);
		}
	}
	const file = $derived((params?.name ?? 'препис').replace(/\.[^.]+$/, ''));
	const word = () => {
		const language = LANGUAGE_TEXT[params!.language] ?? params!.language;
		saveFile(`${file}.docx`, DOCX_TYPE, transcriptDocx(file, `${length} · ${language}`, said));
	};
	const text = () => saveFile(`${file}.txt`, 'text/plain;charset=utf-8', transcriptText(said));
	const srt = () => saveFile(`${file}.srt`, 'text/plain;charset=utf-8', transcriptSrt(said));
</script>

<svelte:head>
	<title>Реч в текст · {network.view?.name} · Рояк</title>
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
	<section class="card head" data-testid="transcript" data-status={job.status}>
		<div class="title">
			<span class="icon"><Icon name="mic" size={22} /></span>
			<div>
				<h2>{params.name ?? 'Реч в текст'}</h2>
				<p class="muted">
					{length} · {LANGUAGE_TEXT[params.language] ?? params.language} · {heard} от {said.length}
					части
				</p>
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
			<div style:width="{(100 * heard) / Math.max(said.length, 1)}%"></div>
		</div>
		<div class="actions">
			{#if heard > 0}
				<button onclick={word} data-testid="download-word">Изтегли за Word</button>
				<button class="secondary" onclick={srt}>Субтитри</button>
				<button class="secondary" onclick={text} data-testid="download-text">Само текст</button>
			{/if}
			{#if admin && running}
				<ConfirmButton label="Спри" confirm="Да се спре ли преписът?" onconfirm={stop} />
			{/if}
		</div>
		{#if running}
			<ReadyNote
				job={job.id}
				which="Трябва компютър с видеокарта и отворена страница на Рояк в Chrome или Edge. Телефон не може."
			/>
			<TellMe job={job.id} name={`Препис · ${params.name ?? 'запис'}`} />
		{/if}
		{#if jobError(job)}<p class="notice bad">{jobError(job)}</p>{/if}
	</section>

	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

	<section class="card">
		<ol class="said">
			{#each said as s (s.chunk.start_ms)}
				<li data-testid="said" data-heard={s.text !== null}>
					<span class="at mono muted">{clock(s.chunk.start_ms)}</span>
					{#if s.text === null}
						<span class="muted">{running ? 'преписва се…' : '—'}</span>
					{:else}
						<span>{s.text.trim() || '(без думи)'}</span>
					{/if}
				</li>
			{/each}
		</ol>
	</section>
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
	.said {
		display: grid;
		gap: var(--s-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.said li {
		display: grid;
		grid-template-columns: 4.5rem 1fr;
		gap: var(--s-2);
		max-width: 80ch;
		line-height: 1.6;
	}
	.at {
		font-size: var(--text-sm);
		line-height: 1.9;
	}
</style>
