<script lang="ts">
	import { modelName } from '#lib/model-name.ts';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText, isMissing } from '#lib/api.ts';
	import { jobError } from '#lib/console/job-error.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { ImgJobParams } from '#lib/protocol/ImgJobParams.ts';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';

	// Pictures made by the swarm (spec 0028): a gallery that fills as each prompt's picture
	// is decided by the devices that drew it.
	const network = useNetwork();
	const id = $derived(page.params.id!);
	const jobId = $derived(page.params.job!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);

	let job = $state<JobSummary | null>(null);
	let error = $state<string | null>(null);
	let missing = $state(false);
	/** Prompts whose picture is decided; only those are asked for. */
	let ready = $state<Set<number>>(new Set());
	let open = $state<number | null>(null);

	const base = $derived(`/api/networks/${id}/jobs/${jobId}`);
	const unfinished = (j: JobSummary | null) =>
		!j || j.status === 'queued' || j.status === 'running';
	async function load() {
		try {
			const before = job?.units_done ?? -1;
			job = await api<JobSummary>(base);
			if (job.units_done !== before) {
				const list = await api<{ ready: number[] }>(`${base}/pictures`);
				ready = new Set(list.ready);
			}
			error = null;
		} catch (e) {
			if (isMissing(e)) missing = true;
			else error = failureText(e);
		}
	}
	$effect(() => {
		void load();
		const timer = setInterval(() => {
			if (unfinished(job)) void load();
		}, 2000);
		return () => clearInterval(timer);
	});

	const params = $derived(job?.params as ImgJobParams | undefined);
	const picture = (i: number) => `${base}/pictures/${i}`;
	const phase = $derived.by(() => {
		if (!job) return '';
		if (job.error === 'cancelled') return 'спряна';
		if (job.status === 'failed') return 'неуспешна';
		if (job.status === 'done') return 'готова';
		return job.status === 'queued' ? 'чака компютри' : 'рисува се';
	});

	async function stop() {
		try {
			await api(`${base}/cancel`, { body: {} });
			await load();
		} catch (e) {
			error = failureText(e);
		}
	}

	function onkey(e: KeyboardEvent) {
		const at = open;
		if (at === null || !params) return;
		const n = params.prompts.length;
		if (e.key === 'Escape') open = null;
		else if (e.key === 'ArrowRight') open = (at + 1) % n;
		else if (e.key === 'ArrowLeft') open = (at + n - 1) % n;
	}
</script>

<svelte:window onkeydown={onkey} />

<svelte:head>
	<title>Картини · {network.name} · Рояк</title>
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
	<section class="card head" data-testid="pictures" data-phase={phase}>
		<div class="title">
			<span class="icon"><Icon name="image" size={22} /></span>
			<div>
				<h2>Картини с ИИ · {modelName(params.model)}</h2>
				<p class="muted">
					{job.units_done} от {job.units_total} готови · всяка проверена от {job.quorum}
					{job.quorum === 1 ? 'компютър' : 'компютъра'}
				</p>
			</div>
			<span
				class="badge"
				class:live={phase === 'рисува се'}
				class:ok={phase === 'готова'}
				class:bad={phase === 'неуспешна'}
			>
				{phase}
			</span>
		</div>
		<div class="progress" aria-hidden="true">
			<div style:width="{(100 * job.units_done) / Math.max(job.units_total, 1)}%"></div>
		</div>
		{#if admin && unfinished(job)}
			<div class="actions">
				<ConfirmButton label="Спри" confirm="Да се спре ли задачата?" onconfirm={stop} />
			</div>
		{/if}
		{#if jobError(job)}<p class="notice bad">{jobError(job)}</p>{/if}
	</section>

	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

	<section class="gallery" data-testid="gallery">
		{#each params.prompts as prompt, i (i)}
			<figure class:ready={ready.has(i)} data-testid="picture" data-ready={ready.has(i)}>
				<button
					class="frame"
					disabled={!ready.has(i)}
					onclick={() => (open = i)}
					aria-label={ready.has(i)
						? `Покажи картина ${i + 1} в голям размер`
						: `Картина ${i + 1}: рисува се…`}
				>
					{#if ready.has(i)}
						<img src={picture(i)} alt={prompt} loading="lazy" />
					{:else}
						<span class="waiting muted">рисува се…</span>
					{/if}
				</button>
				<figcaption>{prompt}</figcaption>
			</figure>
		{/each}
	</section>

	{#if open !== null}
		<div
			class="viewer"
			role="dialog"
			aria-modal="true"
			aria-label={params.prompts[open]}
			tabindex="-1"
			onclick={() => (open = null)}
			onkeydown={() => {}}
		>
			<img src={picture(open)} alt={params.prompts[open]} />
			<p>{params.prompts[open]}</p>
		</div>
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
	.gallery {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 11rem), 1fr));
		gap: var(--s-3);
	}
	figure {
		margin: 0;
		display: grid;
		gap: var(--s-2);
	}
	.frame {
		position: relative;
		display: block;
		width: 100%;
		aspect-ratio: 1;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: 12px;
		background: var(--surface-2, var(--bg));
		cursor: zoom-in;
	}
	.frame:disabled {
		cursor: default;
	}
	.frame img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}
	figure.ready .frame img {
		animation: appear 0.4s ease-out;
	}
	@keyframes appear {
		from {
			opacity: 0;
			transform: scale(0.98);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		figure.ready .frame img {
			animation: none;
		}
	}
	.waiting {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		font-size: var(--text-sm);
	}
	figcaption {
		font-size: var(--text-sm);
		overflow-wrap: anywhere;
	}
	.viewer {
		position: fixed;
		inset: 0;
		z-index: 50;
		display: grid;
		place-items: center;
		align-content: center;
		gap: var(--s-3);
		padding: var(--s-4);
		background: rgb(0 0 0 / 0.82);
		color: #fff;
		cursor: zoom-out;
	}
	.viewer img {
		max-width: min(100%, 1024px);
		max-height: 80vh;
		border-radius: 12px;
	}
	.viewer p {
		margin: 0;
		max-width: 60ch;
		text-align: center;
	}
</style>
