<script lang="ts">
	import { shownName } from '#lib/ui/language.ts';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText } from '#lib/api.ts';
	import { account } from '#lib/account.svelte.ts';
	import { networks } from '#lib/console/networks.svelte.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import { spotlights } from '#lib/ui/interact.ts';
	import type { NetworkView } from '#lib/protocol/NetworkView.ts';

	let name = $state('');
	let error = $state<string | null>(null);
	let busy = $state(false);

	// Whoever has one network of their own lands in it; the links to the list say `?all`.
	const only = $derived(
		!page.url.searchParams.has('all') && networks.list.length === 1 && !networks.list[0].public
			? networks.list[0].id
			: null
	);
	$effect(() => {
		if (only) void goto(resolve('/app/n/[id]', { id: only }), { replaceState: true });
	});

	async function create(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		error = null;
		try {
			const n = await api<NetworkView>('/api/networks', { body: { name } });
			await networks.reload();
			await goto(resolve('/app/n/[id]', { id: n.id }));
		} catch (e) {
			error = failureText(e);
		} finally {
			busy = false;
		}
	}

	const roleText = { owner: 'собственик', admin: 'администратор', viewer: 'наблюдател' };
</script>

<svelte:head>
	<title>Моите мрежи · Рояк</title>
</svelte:head>

<header class="page-head">
	<span class="eyebrow">Моите мрежи</span>
	<h1>Здравейте, {account.me?.name}</h1>
	<p>
		Всяка мрежа е ваша група от устройства: кабинет, лаборатория, екип. Устройствата в нея
		изчисляват само вашите задачи.
	</p>
</header>

{#if networks.list.length > 0}
	<section class="nets" use:spotlights>
		{#each networks.list as n (n.id)}
			<a
				class="card spot net"
				href={resolve('/app/n/[id]', { id: n.id })}
				data-testid="network-tile"
			>
				<div class="net-top">
					<span class="icon-tile"><Icon name={n.public ? 'globe' : 'chip'} size={20} /></span>
					<span class="badge">{roleText[n.role]}</span>
				</div>
				<h2>{shownName(n.name)}</h2>
				<p class="muted">
					<span class="online" class:on={n.devices_online > 0}></span>
					{n.devices_online} на линия · {n.devices_total} общо
					{#if n.paused}· <strong>на пауза</strong>{/if}
				</p>
			</a>
		{/each}
	</section>
{/if}

<section class="card create">
	<h2>{networks.list.length ? 'Нова мрежа' : 'Създайте първата си мрежа'}</h2>
	<p class="muted">
		Дайте ѝ име, което хората ще разпознаят, например „Кабинет 12“ или „Лаборатория по физика“.
	</p>
	<form onsubmit={create}>
		<input
			placeholder="Име на мрежата"
			required
			maxlength="80"
			bind:value={name}
			aria-label="Име на мрежата"
			data-testid="new-network-name"
		/>
		<button type="submit" disabled={busy || !name.trim()}>Създай</button>
	</form>
	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
</section>

<style>
	.nets {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 240px), 1fr));
		gap: var(--s-4);
		margin-bottom: var(--s-5);
	}
	.net {
		display: grid;
		gap: var(--s-2);
		color: var(--text);
		text-decoration: none;
		transition:
			transform var(--base) var(--ease),
			box-shadow var(--base) var(--ease);
	}
	.net:hover {
		transform: translateY(-3px);
		box-shadow:
			inset 0 1px 0 var(--glass-highlight),
			var(--shadow-lg);
	}
	.net-top {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
	}
	.net h2 {
		font-size: var(--text-lg);
		margin: var(--s-2) 0 0;
		overflow-wrap: anywhere;
	}
	.net p {
		margin: 0;
		font-size: var(--text-sm);
		display: flex;
		align-items: center;
		gap: 6px;
		flex-wrap: wrap;
	}
	.net {
		overflow: hidden;
	}
	/* A faint comb in the corner of each network. */
	.net::after {
		opacity: 1 !important;
		background: radial-gradient(
			420px circle at var(--px, 120%) var(--py, -20%),
			color-mix(in srgb, var(--brand) 9%, transparent),
			transparent 65%
		) !important;
	}
	.icon-tile {
		display: inline-grid;
		place-items: center;
		width: 42px;
		height: 48.5px;
		clip-path: var(--hex);
		background: var(--brand-soft);
		color: var(--brand-ink);
		transition:
			background-color var(--base) var(--ease),
			color var(--base) var(--ease);
	}
	@media (hover: hover) {
		.net:hover .icon-tile {
			background: var(--brand);
			color: var(--on-brand);
		}
	}
	.online {
		width: 9px;
		height: 10.4px;
		clip-path: var(--hex);
		background: var(--border-strong);
	}
	.online.on {
		background: var(--ok);
	}
	.create {
		border-style: dashed;
		border-color: color-mix(in srgb, var(--brand) 30%, var(--border));
		background: transparent;
		box-shadow: none;
	}
	.create h2 {
		font-size: var(--text-lg);
	}
	.create form {
		display: flex;
		gap: var(--s-3);
		margin-top: var(--s-3);
	}
	.create .notice {
		margin: var(--s-3) 0 0;
	}
	@media (max-width: 520px) {
		.create form {
			flex-direction: column;
		}
	}
	/* Phones: the large title carries the screen; no label above it. */
	@media (max-width: 760px) {
		.eyebrow {
			display: none;
		}
	}
</style>
