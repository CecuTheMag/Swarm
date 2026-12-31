<script lang="ts">
	import { shownName } from '#lib/ui/language.ts';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import { account } from '#lib/account.svelte.ts';
	import EndedJobs from '#lib/console/EndedJobs.svelte';
	import { networks } from '#lib/console/networks.svelte.ts';
	import { accessRequests } from '#lib/console/requests.svelte.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();
	let ready = $state(false);

	onMount(async () => {
		const me = await account.refresh().catch(() => null);
		if (!me) {
			// eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a query is added
			await goto(`${resolve('/login')}?next=${encodeURIComponent(page.url.pathname)}`, {
				replaceState: true
			});
			return;
		}
		await networks.reload();
		ready = true;
		// Nobody mails the admin that someone asks for access: the sidebar says so.
		if (me.is_admin && !me.second_step_first) await accessRequests.reload().catch(() => {});
	});

	async function logout() {
		await account.logout();
		await goto(resolve('/login'));
	}

	const path = $derived(page.url.pathname);
	// The live view takes the whole screen.
	const fullscreen = $derived(path.endsWith('/live'));
</script>

{#if ready && account.me}
	<EndedJobs />
	{#if fullscreen}
		{@render children()}
	{:else}
		<div class="console">
			<aside class="side glass" class:index={path === resolve('/app')} aria-label="Мрежи">
				<div class="side-head">
					<span class="eyebrow">Моите мрежи</span>
				</div>
				<nav class="nets">
					{#each networks.list as n (n.id)}
						<a
							href={resolve('/app/n/[id]', { id: n.id })}
							aria-current={path.startsWith(resolve('/app/n/[id]', { id: n.id }))
								? 'page'
								: undefined}
							data-testid="nav-network"
						>
							<span class="dot-wrap">
								<span class="dot" class:on={n.devices_online > 0}></span>
							</span>
							<span class="net-name">{shownName(n.name)}</span>
							<span class="count">{n.devices_online}</span>
						</a>
					{/each}
				</nav>
				<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a query is added -->
				<a class="button secondary sm new" href={`${resolve('/app')}?all`}>
					<Icon name="bolt" size={16} /> Нова мрежа
				</a>
				<div class="me">
					<a href={resolve('/guide')}><Icon name="info" size={16} /> Ръководство</a>
					{#if account.me.is_admin}
						<a
							href={resolve('/app/admin')}
							aria-current={path === resolve('/app/admin') ? 'page' : undefined}
						>
							<Icon name="shield" size={16} /> Администрация
							{#if accessRequests.waiting}
								<span class="count" title="Молби за достъп">{accessRequests.waiting}</span>
							{/if}
						</a>
					{/if}
					<a
						class="who"
						href={resolve('/app/me')}
						aria-current={path === resolve('/app/me') ? 'page' : undefined}
						data-testid="my-account"
					>
						<span class="avatar" aria-hidden="true">
							{account.me.name.slice(0, 1).toUpperCase()}
						</span>
						<span class="muted long">
							<span class="name">{account.me.name}</span><br /><small>{account.me.email}</small>
						</span>
						<span class="brief">Моят профил</span>
					</a>
					<button class="ghost sm" onclick={logout} data-testid="logout">Изход</button>
				</div>
			</aside>
			<main class="content">
				{@render children()}
			</main>
		</div>
	{/if}
{:else}
	<main class="loading" aria-busy="true"><span class="spinner"></span></main>
{/if}

<style>
	.console {
		max-width: var(--page);
		width: 100%;
		margin: 0 auto;
		padding: var(--s-5) var(--gutter) var(--s-8);
		display: grid;
		grid-template-columns: 250px minmax(0, 1fr);
		gap: var(--s-5);
		align-items: start;
	}
	.side {
		position: sticky;
		top: 92px;
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: var(--s-3);
		padding: var(--s-4) var(--s-3);
		border-radius: var(--radius-lg);
	}
	.side-head {
		padding: 0 10px;
	}
	.side-head .eyebrow {
		margin: 0;
	}
	.nets {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: 2px;
	}
	.nets a,
	.me a {
		position: relative;
		display: flex;
		align-items: center;
		gap: 10px;
		min-width: 0;
		padding: 10px 10px;
		border-radius: 12px;
		color: var(--muted);
		text-decoration: none;
		font-size: var(--text-sm);
		font-weight: 450;
		transition:
			background-color var(--fast) var(--ease),
			color var(--fast) var(--ease);
	}
	@media (hover: hover) {
		.nets a:hover,
		.me a:hover {
			background: var(--fill);
			color: var(--text);
		}
	}
	.nets a[aria-current='page'],
	.me a[aria-current='page'] {
		background: var(--brand-soft);
		color: var(--text);
		font-weight: 560;
	}
	/* The current network: a honey bar at the edge. */
	.nets a[aria-current='page']::before {
		content: '';
		position: absolute;
		left: -12px;
		top: 10px;
		bottom: 10px;
		width: 3px;
		border-radius: 0 3px 3px 0;
		background: var(--brand);
		box-shadow: 0 0 10px var(--brand-glow);
	}
	.dot-wrap {
		display: grid;
		place-items: center;
		width: 12px;
		flex: none;
	}
	.nets .dot {
		width: 9px;
		height: 10.4px;
		border-radius: 0;
		clip-path: var(--hex);
		background: var(--border-strong);
	}
	.nets .dot.on {
		background: var(--ok);
		animation: alive 2.4s var(--ease-in-out) infinite;
	}
	@keyframes alive {
		50% {
			opacity: 0.45;
		}
	}
	.net-name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.count {
		flex: none;
		min-width: 22px;
		padding: 1px 7px;
		border-radius: var(--pill);
		background: var(--fill);
		color: var(--muted);
		text-align: center;
		font-family: var(--font-mono);
		font-variant-numeric: tabular-nums;
		font-size: 0.6875rem;
	}
	.new {
		justify-self: start;
		margin-left: 6px;
	}
	.me {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: var(--s-2);
		border-top: 1px solid var(--border);
		padding-top: var(--s-3);
		margin-top: var(--s-2);
	}
	.who {
		display: flex;
		align-items: center;
		gap: 10px;
		min-width: 0;
		font-size: var(--text-sm);
		overflow-wrap: anywhere;
		padding: 4px 10px;
		line-height: 1.3;
	}
	.who .brief {
		display: none;
	}
	.who .name {
		color: var(--text);
		font-weight: 560;
	}
	.avatar {
		flex: none;
		display: grid;
		place-items: center;
		width: 34px;
		height: 39.3px;
		clip-path: var(--hex);
		background: linear-gradient(170deg, var(--brand-strong), var(--brand-deep));
		color: var(--on-brand);
		font-weight: 700;
		font-size: var(--text-sm);
	}
	.me button {
		justify-self: start;
		margin-left: 2px;
	}
	.content {
		min-width: 0;
		max-width: none;
		margin: 0;
		padding: 0;
		/* The footer does not come up while a page's data is on its way. */
		min-height: 80vh;
	}
	.loading {
		display: grid;
		place-items: center;
		min-height: 50vh;
	}
	/* Loading: a cell turning. */
	.spinner {
		width: 30px;
		height: 34.6px;
		clip-path: var(--hex);
		background: conic-gradient(var(--brand) 0 25%, var(--fill-strong) 0);
		animation: turn 1.1s linear infinite;
	}
	@keyframes turn {
		to {
			transform: rotate(360deg);
		}
	}
	@media (max-width: 900px) {
		.console {
			grid-template-columns: minmax(0, 1fr);
		}
		.side {
			position: static;
		}
		.nets {
			display: flex;
			gap: 6px;
			overflow-x: auto;
			padding-bottom: 4px;
		}
		.nets a {
			flex: none;
			border: 1px solid var(--border);
		}
		.me {
			display: flex;
			flex-wrap: wrap;
			align-items: center;
		}
		.who .long,
		.who .avatar {
			display: none;
		}
		.who .brief {
			display: inline;
		}
	}

	/* Phones: the networks are the console's first screen and each network screen has a
	   back link, so the panel only carries the account, at the end of the first screen. */
	@media (max-width: 760px) {
		.side {
			display: none;
		}
		.side.index {
			display: grid;
			order: 2;
			margin-top: var(--s-6);
		}
		.side.index .side-head,
		.side.index .nets,
		.side.index .new {
			display: none;
		}
		.side.index .me {
			border-top: 0;
			margin: 0;
			padding: 0;
		}
		.side.index .who {
			display: block;
		}
	}
</style>
