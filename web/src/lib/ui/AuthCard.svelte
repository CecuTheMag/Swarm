<script lang="ts">
	import type { Snippet } from 'svelte';
	import Logo from '#lib/ui/Logo.svelte';

	// The one card of the pages before signing in: asking for access, a new password.
	let {
		title,
		onsubmit,
		children
	}: { title: string; onsubmit?: (e: SubmitEvent) => void; children: Snippet } = $props();
</script>

<svelte:head>
	<title>{title} · Рояк</title>
</svelte:head>

{#snippet inside()}
	<Logo size={40} />
	<h1>{title}</h1>
	{@render children()}
{/snippet}

<main>
	{#if onsubmit}
		<form class="card box" {onsubmit}>{@render inside()}</form>
	{:else}
		<div class="card box">{@render inside()}</div>
	{/if}
</main>

<style>
	main {
		max-width: 460px;
		padding-top: var(--s-7);
	}
	.box {
		display: grid;
		gap: var(--s-4);
		padding: var(--s-6) var(--s-5);
	}
	h1 {
		margin: var(--s-2) 0 0;
		font-size: var(--text-xl);
	}
	.box > :global(p) {
		margin: 0;
	}
</style>
