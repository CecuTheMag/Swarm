<script lang="ts">
	import { goto } from '$app/navigation';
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
	import { carryTexts } from '#lib/console/texts.ts';
	import Said from '#lib/console/Said.svelte';
	import { corrected } from '#lib/console/transcript.ts';
	import { flags } from '#lib/flags.svelte.ts';
	import ReadyNote from '#lib/console/ReadyNote.svelte';
	import TellMe from '#lib/console/TellMe.svelte';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import { asrCatalogText } from '#lib/templates.ts';
	import type { AsrCatalog } from '#lib/protocol/AsrCatalog.ts';
	import type { AsrJobParams } from '#lib/protocol/AsrJobParams.ts';
	import type { JobOutputs } from '#lib/protocol/JobOutputs.ts';
	import type { TranscriptEdit } from '#lib/protocol/TranscriptEdit.ts';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';

	// A recording's transcript (spec 0036), filling in as the network's computers hear its
	// pieces.
	const network = useNetwork();
	const id = $derived(page.params.id!);
	const jobId = $derived(page.params.job!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);

	let job = $state<JobSummary | null>(null);
	let texts = $state<(string | null)[]>([]);
	let edits = $state<TranscriptEdit[]>([]);
	let error = $state<string | null>(null);
	let missing = $state(false);

	const base = $derived(`/api/networks/${id}/jobs/${jobId}`);
	async function load() {
		try {
			const [j, o, e] = await Promise.all([
				api<JobSummary>(base),
				api<JobOutputs>(`${base}/outputs`),
				api<TranscriptEdit[]>(`${base}/transcript`)
			]);
			job = j;
			edits = e;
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
	const size = $derived.by(() => {
		const model = (JSON.parse(asrCatalogText) as AsrCatalog).models.find(
			(m) => m.id === params?.model
		);
		return model && Math.round(model.files.reduce((sum, file) => sum + file.size, 0) / 1e6);
	});
	const said = $derived(
		(params?.chunks ?? []).map((chunk, i) => ({
			chunk,
			text: edits.find((e) => e.piece === i)?.text ?? texts[i] ?? null
		}))
	);
	const heard = $derived(said.filter((s) => s.text !== null).length);
	const fixed = $derived(corrected(texts, edits));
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
	/** The text goes to the page for texts, where it is seen before anything starts. */
	async function summarise() {
		carryTexts([transcriptText(said)]);
		await goto(resolve('/app/n/[id]/start/texts', { id }));
	}
	void flags.load();
	const srt = () => saveFile(`${file}.srt`, 'text/plain;charset=utf-8', transcriptSrt(said));
</script>

<svelte:head>
	<title>Реч в текст · {network.name} · Рояк</title>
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
			{#if admin && job.status === 'done' && heard > 0 && flags.on('ai_jobs')}
				<button class="secondary" onclick={summarise} data-testid="summarise">Обобщи с ИИ</button>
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
		{#if running && heard === 0}
			<p class="muted small" data-testid="first-model">
				Компютър, който за първи път превръща реч в текст, първо изтегля модела{size
					? ` (${size} MB)`
					: ''}. Това може да отнеме няколко минути и се прави веднъж. Докъде е стигнал, се вижда на
				неговия екран.
			</p>
		{/if}
		{#if fixed.changed > 0}
			<p class="muted small" data-testid="corrected">
				Поправени думи: {fixed.changed} от {fixed.words} ({(
					(100 * fixed.changed) /
					Math.max(fixed.words, 1)
				).toLocaleString('bg-BG', { maximumFractionDigits: 1 })} %), в {fixed.parts} от {said.length}
				части.
			</p>
		{/if}
		{#if jobError(job)}<p class="notice bad">{jobError(job)}</p>{/if}
	</section>

	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

	<section class="card">
		<Said
			url={`${base}/transcript`}
			chunks={params.chunks}
			heard={params.chunks.map((_, i) => texts[i] ?? null)}
			{running}
			{admin}
			bind:edits
		/>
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
</style>
