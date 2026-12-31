<script lang="ts">
	// Before the sections: a rule of their own wins over a shared one of equal weight.
	import '#lib/home/home.css';
	import { onDestroy, onMount } from 'svelte';
	import { LiveDashboard } from '#lib/dashboard/live.svelte.ts';
	import { spotlights } from '#lib/ui/interact.ts';
	import Hero from '#lib/home/Hero.svelte';
	import Proof from '#lib/home/Proof.svelte';
	import Steps from '#lib/home/Steps.svelte';
	import Uses from '#lib/home/Uses.svelte';
	import Safety from '#lib/home/Safety.svelte';
	import Trust from '#lib/home/Trust.svelte';
	import Organisations from '#lib/home/Organisations.svelte';
	import Schools from '#lib/home/Schools.svelte';
	import Cta from '#lib/home/Cta.svelte';
	import PhoneLinks from '#lib/home/PhoneLinks.svelte';

	// The public face of the project: what it is, how to join, why it is safe. Each section
	// is a component in $lib/home.
	const live = new LiveDashboard();
	onMount(() => live.start());
	onDestroy(() => live.stop());
</script>

<svelte:head>
	<title>Рояк · суперкомпютър от устройствата около нас</title>
</svelte:head>

<main class="home" use:spotlights>
	<Hero {live} />
	<Proof />
	<Steps />
	<Uses />
	<Safety />
	<Trust />
	<Organisations />
	<Schools />
	<Cta />
	<PhoneLinks />
</main>
