<script lang="ts">
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { LiveDashboard } from '#lib/dashboard/live.svelte.ts';
	import { sortedJobs } from '#lib/dashboard/state.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { consoleView } from '#lib/console/view.svelte.ts';
	import JobList from '#lib/console/JobList.svelte';
	import NewJob from '#lib/console/job-forms/NewJob.svelte';

	const network = useNetwork();
	const id = $derived(page.params.id!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);

	let live = $state<LiveDashboard | null>(null);
	$effect(() => {
		const l = new LiveDashboard(undefined, `/ws/networks/${id}/live`);
		l.start();
		live = l;
		return () => l.stop();
	});
	const jobs = $derived(live ? sortedJobs(live.state) : []);
</script>

<svelte:head>
	<title>Задачи · {network.name} · Рояк</title>
</svelte:head>

{#if admin && !consoleView.full}
	<div class="simple">
		<a class="button" href={resolve('/app/n/[id]', { id })}>Нова задача</a>
		<button
			type="button"
			class="ghost"
			onclick={() => consoleView.set(true)}
			data-testid="all-kinds"
		>
			Всички видове задачи
		</button>
	</div>
{:else if admin}
	<NewJob />
{/if}

<JobList {jobs} />

<style>
	.simple {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-3);
		margin-bottom: var(--s-4);
	}
</style>
