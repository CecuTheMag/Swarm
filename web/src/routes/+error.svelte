<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import Icon from '#lib/ui/Icon.svelte';
	import { secrets } from '#lib/ui/secrets.svelte.ts';

	// A page that does not exist is an empty cell of the comb, and a bee looking for it.
	// Finding one counts as one of the hive's secrets.
	const missing = $derived(page.status === 404);
	// A hexagon of 19 cells (axial coordinates, radius 2); the middle one is empty.
	const cells: { x: number; y: number; empty: boolean; i: number }[] = [];
	for (let q = -2; q <= 2; q++) {
		for (let r = Math.max(-2, -q - 2); r <= Math.min(2, -q + 2); r++) {
			cells.push({
				x: 26 * Math.sqrt(3) * (q + r / 2),
				y: 26 * 1.5 * r,
				empty: q === 0 && r === 0,
				i: cells.length
			});
		}
	}
	const hex =
		Array.from({ length: 6 }, (_, k) => {
			const a = (Math.PI / 3) * k + Math.PI / 6;
			return `${k ? 'L' : 'M'}${(24 * Math.cos(a)).toFixed(2)} ${(24 * Math.sin(a)).toFixed(2)}`;
		}).join(' ') + 'Z';
	onMount(() => {
		if (page.status === 404) {
			secrets.reveal('lost');
			setTimeout(() => secrets.play('flyby'), 600);
		}
	});
</script>

<svelte:head>
	<title>{missing ? 'Празна клетка' : 'Грешка'} · Рояк</title>
</svelte:head>

<main class="lost">
	<svg class="comb" viewBox="-130 -110 260 220" aria-hidden="true">
		{#each cells as c (c.i)}
			<path
				class="c"
				class:empty={c.empty}
				d={hex}
				transform="translate({c.x.toFixed(1)} {c.y.toFixed(1)})"
				style:--i={Math.hypot(c.x, c.y) / 26}
			/>
		{/each}
	</svg>
	<span class="eyebrow mono">{page.status}</span>
	<h1>
		{#if missing}Тази клетка е <span class="serif honey-text">празна</span>.{:else}Нещо се обърка.{/if}
	</h1>
	<p class="muted">
		{#if missing}
			Пчелата обиколи целия кошер и не намери страницата
			<code>{page.url.pathname}</code>. Може връзката да е стара или да има грешка в адреса.
		{:else}
			{page.error?.message ?? 'Опитайте отново след малко.'}
		{/if}
	</p>
	<div class="acts">
		<a class="button lg" href={resolve('/')}>Към началото <Icon name="arrow" size={18} /></a>
		<a class="button lg secondary" href={resolve('/worker')}>Включи се</a>
	</div>
</main>

<style>
	.lost {
		display: grid;
		justify-items: center;
		text-align: center;
		max-width: 680px;
		padding-top: var(--s-8);
	}
	.comb {
		width: min(280px, 70vw);
		margin-bottom: var(--s-5);
		overflow: visible;
	}
	.c {
		fill: var(--brand);
		opacity: 0.85;
		transform-box: fill-box;
		transform-origin: center;
		animation: in 700ms var(--spring) both;
		animation-delay: calc(var(--i) * 90ms);
	}
	.c.empty {
		fill: none;
		stroke: var(--brand);
		stroke-width: 1.5;
		stroke-dasharray: 4 4;
		opacity: 1;
		animation:
			in 700ms var(--spring) both,
			search 1.6s linear infinite;
	}
	@keyframes in {
		from {
			scale: 0.2;
			opacity: 0;
		}
	}
	@keyframes search {
		to {
			stroke-dashoffset: -16;
		}
	}
	h1 {
		font-size: clamp(2.2rem, 1.3rem + 3.6vw, 3.6rem);
		letter-spacing: -0.045em;
	}
	p {
		font-size: var(--text-lg);
		max-width: 50ch;
	}
	.acts {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: var(--s-3);
		margin-top: var(--s-4);
	}
</style>
