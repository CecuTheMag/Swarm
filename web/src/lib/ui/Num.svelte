<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { tween } from './interact.ts';

	// A number that rolls to its value: from zero the first time it scrolls into view, and
	// from the old value whenever the value changes. Without JavaScript it is simply the
	// value. Screen readers get the final value only.

	let {
		value,
		format = (n: number) => Math.round(n).toLocaleString('bg-BG'),
		ms = 1100
	}: { value: number; format?: (n: number) => string; ms?: number } = $props();

	let shown = $state(untrack(() => value));
	let seen = false;
	let el: HTMLSpanElement;
	let stop = () => {};

	$effect(() => {
		const to = value;
		if (!seen) return;
		stop();
		stop = tween(
			untrack(() => shown),
			to,
			ms,
			(v) => (shown = v)
		);
	});

	onMount(() => {
		if (typeof IntersectionObserver === 'undefined') return;
		shown = 0;
		const io = new IntersectionObserver(([e]) => {
			if (!e.isIntersecting) return;
			seen = true;
			io.disconnect();
			stop = tween(0, value, ms, (v) => (shown = v));
		});
		io.observe(el);
		return () => {
			io.disconnect();
			stop();
		};
	});
</script>

<span bind:this={el} class="num-roll">
	<span aria-hidden="true">{format(shown)}</span><span class="visually-hidden">
		{format(value)}
	</span>
</span>

<style>
	.num-roll {
		font-variant-numeric: tabular-nums;
	}
</style>
