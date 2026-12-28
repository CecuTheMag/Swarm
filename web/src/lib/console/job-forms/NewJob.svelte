<script lang="ts">
	import type { Component } from 'svelte';
	import { page } from '$app/state';
	import { api, failureText } from '#lib/api.ts';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import { flags } from '#lib/flags.svelte.ts';
	import type { ImgCatalog } from '#lib/protocol/ImgCatalog.ts';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';
	import { imgCatalogText } from '#lib/templates.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import * as Picture from './Picture.svelte';

	// The form for a job of any kind: each kind's own fields are a component of this folder,
	// fetched when the kind is first chosen, that offers the job's body as `job()`. The first
	// one comes with the page, which then does not move while it loads.
	type Form = { job: () => unknown };
	type Load = () => Promise<{ default: Component<Record<string, never>, Form> }>;

	const network = useNetwork();
	const id = $derived(page.params.id!);
	void flags.load();

	const hasImages = (JSON.parse(imgCatalogText) as ImgCatalog).models.some(
		(m) => !m.test || page.url.searchParams.has('test-models')
	);
	const ai = $derived(flags.on('ai_jobs'));
	const kinds = $derived([
		{ kind: 'pt', icon: 'image', name: 'Изображение' },
		{ kind: 'nn', icon: 'network', name: 'Невронна мрежа' },
		{ kind: 'pi', icon: 'atom', name: 'Числото π' },
		{ kind: 'tt', icon: 'school', name: 'Разписание' },
		{ kind: 'sw', icon: 'dna', name: 'Последователности' },
		{ kind: 'pytest', icon: 'check', name: 'Тестове на Python' },
		{ kind: 'code', icon: 'code', name: 'Код с ИИ', hidden: !ai },
		{ kind: 'ai', icon: 'chip', name: 'Текст с ИИ', hidden: !ai },
		{
			kind: 'img',
			icon: 'image',
			name: 'Картини с ИИ',
			hidden: !ai || !flags.on('ai_images') || !hasImages
		},
		{ kind: 'asr', icon: 'mic', name: 'Реч в текст', hidden: !ai || network.view?.public },
		{ kind: 'program', icon: 'code', name: 'Своя програма' }
	] as const);
	type Kind = (typeof kinds)[number]['kind'];

	const LOAD: Record<Kind, Load> = {
		pt: () => Promise.resolve(Picture),
		nn: () => import('./Sweep.svelte'),
		pi: () => import('./Pi.svelte'),
		tt: () => import('./Timetable.svelte'),
		sw: () => import('./Sequences.svelte'),
		pytest: () => import('./PythonTests.svelte'),
		code: () => import('./Code.svelte'),
		ai: () => import('./Questions.svelte'),
		img: () => import('./Pictures.svelte'),
		asr: () => import('./Speech.svelte'),
		program: () => import('./Program.svelte')
	};

	let chosen = $state<Kind>('pt');
	/** The kinds looked at so far: their fields stay, so what was typed is not lost. */
	let opened = $state<{ kind: Kind; form: ReturnType<Load> }[]>([]);
	const forms = $state<Partial<Record<Kind, Form>>>({});

	function choose(kind: Kind) {
		chosen = kind;
		if (!opened.some((o) => o.kind === kind)) opened.push({ kind, form: LOAD[kind]() });
	}
	choose('pt');

	let error = $state<string | null>(null);
	let busy = $state(false);

	async function start(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		error = null;
		try {
			await api<JobSummary>(`/api/networks/${id}/jobs`, { body: await forms[chosen]?.job() });
		} catch (e) {
			error = failureText(e);
		} finally {
			busy = false;
		}
	}
</script>

<section class="card new">
	<h2>Нова задача</h2>
	<form onsubmit={start}>
		<div class="segmented kinds stack-sm" role="group" aria-label="Какво да се изчисли">
			{#each kinds.filter((k) => !('hidden' in k && k.hidden)) as { kind, icon, name } (kind)}
				<button
					type="button"
					aria-pressed={chosen === kind}
					onclick={() => choose(kind)}
					data-testid="kind-{kind}"
				>
					<Icon name={icon} size={16} />
					{name}
				</button>
			{/each}
		</div>

		{#each opened as { kind, form } (kind)}
			<!-- Disabled when not shown: its required fields do not hold back another kind's job. -->
			<fieldset
				class="kind"
				data-testid="fields-{kind}"
				hidden={chosen !== kind}
				disabled={chosen !== kind}
			>
				{#await form then { default: Fields }}
					<Fields bind:this={forms[kind]} />
				{:catch}
					<p class="notice bad" role="alert">Формата не се зареди. Презаредете страницата.</p>
				{/await}
			</fieldset>
		{/each}
		{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
		<button type="submit" class="lg" disabled={busy || !forms[chosen]} data-testid="start-job">
			Пусни
		</button>
	</form>
</section>

<style>
	h2 {
		font-size: var(--text-lg);
		margin: 0 0 var(--s-3);
	}
	.new form,
	.kind {
		display: grid;
		gap: var(--s-4);
	}
	.new :global(p) {
		margin: 0;
	}
	/* Six kinds do not fit one row with their icons: they wrap, as rounded rectangles. */
	.kinds {
		justify-self: stretch;
		grid-auto-flow: row;
		grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
		border-radius: 14px;
	}
	.kinds button {
		border-radius: 11px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
	}
	.kinds :global(svg) {
		flex-shrink: 0;
	}
	.new :global(.check) {
		display: flex;
		gap: var(--s-2);
		align-items: center;
	}
	.new :global(.check input) {
		width: auto;
	}
	.new :global(.fields) {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
		gap: var(--s-3);
		margin-top: var(--s-3);
	}
	.kind {
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
	}
	.kind[hidden] {
		display: none;
	}
	.new button[type='submit'] {
		justify-self: start;
	}
	.new :global(.small) {
		font-size: var(--text-xs);
	}
	/* Phones: three long choices read better as a column than squeezed in a row. */
	@media (max-width: 480px) {
		.new :global(.stack-sm) {
			grid-auto-flow: row;
		}
	}

	/* Phones: what to compute is a rail of chips to swipe, not six stacked rows. */
	@media (max-width: 760px) {
		.kinds {
			display: flex;
			gap: 6px;
			margin: 0 calc(-1 * var(--s-5));
			padding: 0 var(--s-5);
			overflow-x: auto;
			scroll-snap-type: x proximity;
			scroll-padding-inline: var(--s-5);
			scrollbar-width: none;
			background: none;
			border-radius: 0;
		}
		.kinds::-webkit-scrollbar {
			display: none;
		}
		.kinds button {
			flex: none;
			scroll-snap-align: start;
			min-height: 44px;
			padding: 8px 16px;
			border-radius: var(--pill);
			white-space: nowrap;
			background: rgb(118 118 128 / 0.12);
		}
		.kinds button :global(svg) {
			display: inline;
		}
	}
</style>
