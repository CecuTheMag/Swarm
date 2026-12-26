<script lang="ts">
	// What ended while the person did something else (spec 0046): said in a line at the
	// bottom, and in the tab's title.
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { endedText, watch } from '#lib/console/watch.svelte.ts';

	onMount(() => watch.start());

	// On the page of the result there is nothing left to say.
	$effect(() => {
		for (const e of watch.ended)
			if (e.path === page.url.pathname && !document.hidden) watch.read(e.job);
	});
	const last = $derived(watch.ended.at(-1));

	// The title belongs to the pages; ours goes in front of it and away again.
	$effect(() => {
		if (!last) return;
		const mark = `${endedText[last.how]}: `;
		const put = () => {
			if (!document.title.startsWith(mark)) document.title = mark + document.title;
		};
		put();
		const titles = new MutationObserver(put);
		titles.observe(document.head, { childList: true, subtree: true, characterData: true });
		const back = () => {
			if (!document.hidden && last.path === page.url.pathname) watch.read(last.job);
		};
		document.addEventListener('visibilitychange', back);
		return () => {
			titles.disconnect();
			document.removeEventListener('visibilitychange', back);
			if (document.title.startsWith(mark)) document.title = document.title.slice(mark.length);
		};
	});
</script>

<div class="ended" role="status">
	{#each watch.ended as e (e.job)}
		<div class="card" data-testid="ended" data-how={e.how}>
			<span><strong>{endedText[e.how]}</strong> {e.name}</span>
			{#if e.how !== 'gone'}
				<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- a path of this site, kept as it was -->
				<a class="button sm" href={e.path} onclick={() => watch.read(e.job)}>Отвори</a>
			{/if}
			<button type="button" class="ghost sm" onclick={() => watch.read(e.job)}>Затвори</button>
		</div>
	{/each}
</div>

<style>
	.ended {
		position: fixed;
		right: var(--s-4);
		bottom: var(--s-4);
		left: var(--s-4);
		z-index: 40;
		display: grid;
		justify-items: center;
		gap: var(--s-2);
		pointer-events: none;
	}
	.card {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--s-2) var(--s-3);
		max-width: 560px;
		padding: var(--s-3) var(--s-4);
		overflow-wrap: anywhere;
		pointer-events: auto;
	}
	/* Above the bar that phones have at the bottom. */
	@media (max-width: 760px) {
		.ended {
			bottom: calc(110px + env(safe-area-inset-bottom));
		}
	}
</style>
