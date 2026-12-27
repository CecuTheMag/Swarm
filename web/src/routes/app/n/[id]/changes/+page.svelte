<script lang="ts">
	import { page } from '$app/state';
	import Changes from '#lib/console/Changes.svelte';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';

	const network = useNetwork();
	const view = $derived(network.view!);
</script>

<svelte:head>
	<title>Промени · {view.name} · Рояк</title>
</svelte:head>

<section class="card">
	<h2>Кой какво промени</h2>
	{#if can(view.role, 'admin')}
		<p class="muted">
			Вижда се от администраторите и собствениците на мрежата. Пази се една година и не може да се
			променя.
		</p>
		<Changes path={`/api/networks/${page.params.id}/journal`} />
	{:else}
		<p class="muted">Вижда се само от администраторите и собствениците на мрежата.</p>
	{/if}
</section>
