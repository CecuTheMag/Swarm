<script lang="ts">
	// „Кажи ми, когато е готово“ (spec 0046), on the page of a job that runs.
	import { page } from '$app/state';
	import { watch } from '#lib/console/watch.svelte.ts';

	let { job, name }: { job: string; name: string } = $props();
	const watching = $derived(watch.has(job));
	/** Whether the browser lets us; known only after it was asked. */
	let allowed = $state(
		typeof Notification !== 'undefined' && Notification.permission === 'granted'
	);

	async function ask() {
		await watch.add({ network: page.params.id!, job, name, path: page.url.pathname });
		allowed = typeof Notification !== 'undefined' && Notification.permission === 'granted';
	}
</script>

{#if watching}
	<p class="muted" role="status" data-testid="telling">
		{allowed
			? 'Ще ви известим.'
			: 'Браузърът не пуска известия, затова ще го пише тук и в заглавието на раздела.'}
		Оставете страница на конзолата отворена, може и на заден план.
		<button type="button" class="ghost sm" onclick={() => watch.remove(job)}>Откажи</button>
	</p>
{:else}
	<button type="button" class="secondary sm" onclick={ask} data-testid="tell-me">
		Кажи ми, когато е готово
	</button>
{/if}

<style>
	p {
		margin: var(--s-2) 0 0;
		font-size: var(--text-sm);
	}
	button {
		justify-self: start;
	}
</style>
