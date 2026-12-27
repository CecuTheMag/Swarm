<script lang="ts">
	import { resolve } from '$app/paths';
	import { account } from '#lib/account.svelte.ts';
	import Changes from '#lib/console/Changes.svelte';
</script>

<svelte:head>
	<title>Промени · Администрация · Рояк</title>
</svelte:head>

<header class="page-head">
	<a class="eyebrow" href={resolve('/app/admin')}>Администрация</a>
	<h1>Кой какво промени</h1>
	<p>Всичко, правено от администраторите на платформата. Пази се една година.</p>
</header>

{#if account.me?.is_admin && !account.me.second_step_first}
	<section class="card">
		<Changes path="/api/admin/journal" />
	</section>
{:else}
	<p class="notice bad">Тази страница е за администратора на платформата.</p>
{/if}
