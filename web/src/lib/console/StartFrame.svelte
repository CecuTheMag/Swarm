<script lang="ts">
	// One of the short pages of „Начало“ (spec 0043): what it does in a sentence, a few
	// choices, one button. `make` gives the job's body; its own page opens after.
	import type { Snippet } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText } from '#lib/api.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';

	let {
		title,
		lead,
		icon,
		button,
		disabled = false,
		result,
		make,
		children
	}: {
		title: string;
		lead: string;
		icon: Parameters<typeof Icon>[1]['name'];
		button: string;
		disabled?: boolean;
		/** The page of the job that shows its result. */
		result: 'timetable' | 'transcript' | 'answers' | 'experiment' | 'alignment';
		make: () => Promise<{ template: string; params: unknown; quorum?: number }>;
		children: Snippet;
	} = $props();

	const network = useNetwork();
	const id = $derived(page.params.id!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function start(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		error = null;
		try {
			const job = await api<JobSummary>(`/api/networks/${id}/jobs`, { body: await make() });
			const at = { id, job: job.id };
			await goto(
				result === 'timetable'
					? resolve('/app/n/[id]/jobs/[job]/timetable', at)
					: result === 'transcript'
						? resolve('/app/n/[id]/jobs/[job]/transcript', at)
						: result === 'experiment'
							? resolve('/app/n/[id]/jobs/[job]/experiment', at)
							: result === 'alignment'
								? resolve('/app/n/[id]/jobs/[job]/alignment', at)
								: resolve('/app/n/[id]/jobs/[job]/answers', at)
			);
		} catch (e) {
			error = failureText(e);
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>{title} · {network.name} · Рояк</title>
</svelte:head>

<a class="up" href={resolve('/app/n/[id]', { id })}><Icon name="arrow" size={14} /> Начало</a>

<section class="card">
	<header>
		<span class="tile"><Icon name={icon} size={24} /></span>
		<div>
			<h2>{title}</h2>
			<p class="muted">{lead}</p>
		</div>
	</header>
	{#if admin}
		<form onsubmit={start}>
			{@render children()}
			{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
			<button type="submit" class="lg" disabled={busy || disabled} data-testid="start">
				{#if busy}<span class="spinner"></span>{/if}
				{button}
			</button>
		</form>
	{:else}
		<p class="notice">
			Задачи пускат собственикът и администраторите на мрежата. Помолете някого от тях да ви даде
			тази роля.
		</p>
	{/if}
</section>

<style>
	.up {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		min-height: 44px;
		color: var(--muted);
		text-decoration: none;
		font-size: var(--text-sm);
	}
	.up :global(svg) {
		transform: scaleX(-1);
	}
	.card {
		display: grid;
		/* Never wider than the page, also when a phone is turned. */
		grid-template-columns: minmax(0, 1fr);
		gap: var(--s-5);
		max-width: 720px;
	}
	header {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: var(--s-4);
		align-items: start;
	}
	h2 {
		margin: 0 0 var(--s-1);
	}
	header p {
		margin: 0;
	}
	.tile {
		display: inline-grid;
		place-items: center;
		width: 48px;
		height: 55.4px;
		clip-path: var(--hex);
		background: var(--brand-soft);
		color: var(--brand-ink);
	}
	form {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: var(--s-4);
	}
	button[type='submit'] {
		justify-self: start;
	}
	@media (max-width: 520px) {
		button[type='submit'] {
			justify-self: stretch;
		}
	}
</style>
