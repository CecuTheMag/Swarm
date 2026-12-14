<script lang="ts">
	import { onMount } from 'svelte';
	import Logo from '$web/lib/ui/Logo.svelte';
	import Icon, { type IconName } from '$web/lib/ui/Icon.svelte';
	import { agent } from './lib/agent.svelte';
	import { account } from './lib/account.svelte';
	import { coder } from './lib/coder.svelte';
	import { describe } from './lib/view';
	import { networkName } from './lib/network.svelte';
	import Overview from './screens/Overview.svelte';
	import ActivityScreen from './screens/Activity.svelte';
	import Computer from './screens/Computer.svelte';
	import Settings from './screens/Settings.svelte';
	import About from './screens/About.svelte';
	import Welcome from './screens/Welcome.svelte';
	import Account from './screens/Account.svelte';
	import Jobs from './screens/Jobs.svelte';
	import Agent from './screens/Agent.svelte';

	type Screen =
		| 'overview'
		| 'activity'
		| 'computer'
		| 'settings'
		| 'jobs'
		| 'agent'
		| 'account'
		| 'about';
	type Item = { id: Screen; label: string; icon: IconName };
	const here: Item[] = [
		{ id: 'overview', label: 'Преглед', icon: 'home' },
		{ id: 'activity', label: 'Активност', icon: 'bolt' },
		{ id: 'computer', label: 'Компютърът', icon: 'chip' },
		{ id: 'settings', label: 'Настройки', icon: 'grid' }
	];
	const team: Item[] = [
		{ id: 'jobs', label: 'Задачи', icon: 'atom' },
		{ id: 'agent', label: 'Агент', icon: 'code' }
	];
	const order: Screen[] = [...here, ...team].map((n) => n.id);
	let screen = $state<Screen>('overview');
	const SKIP = 'swarm-skip-welcome';
	let skipped = $state(localStorage.getItem(SKIP) === '1');

	onMount(() => {
		agent.start();
		account.load();
		return () => agent.stop();
	});

	const welcome = $derived(agent.installed === false && !agent.busy && !skipped);
	const now = $derived(agent.status ? describe(agent.status) : null);
	const network = $derived(
		agent.status ? networkName(agent.status.setup.url, agent.status.setup.network) : null
	);

	function skip() {
		skipped = true;
		localStorage.setItem(SKIP, '1');
		screen = 'account';
	}

	function key(e: KeyboardEvent) {
		// ⌘1–⌘6 move between the screens, as in a native app.
		if ((e.metaKey || e.ctrlKey) && /^[1-6]$/.test(e.key) && !welcome) {
			screen = order[Number(e.key) - 1];
			e.preventDefault();
		}
	}
</script>

<svelte:window onkeydown={key} />

<div class="drag" data-tauri-drag-region></div>

{#snippet link(n: Item)}
	<button
		class="plain item"
		aria-current={screen === n.id ? 'page' : undefined}
		onclick={() => (screen = n.id)}
		title="{n.label} (⌘{order.indexOf(n.id) + 1})"
	>
		<Icon name={n.icon} size={18} />
		<span>{n.label}</span>
		{#if n.id === 'agent' && coder.busy}<i class="busy" aria-label="Работи"></i>{/if}
		{#if n.id === 'agent' && Object.keys(coder.waiting).length}<i class="ask" aria-label="Чака разрешение"></i>{/if}
	</button>
{/snippet}

{#if agent.installed === null}
	<div class="boot" aria-busy="true"></div>
{:else if welcome}
	<Welcome onskip={skip} />
{:else}
	<div class="app">
		<aside class="sidebar">
			<div class="brand" data-tauri-drag-region>
				<Logo size={26} />
				<span>Рояк</span>
			</div>
			<nav aria-label="Раздели">
				<span class="group-label">Този компютър</span>
				{#each here as n (n.id)}{@render link(n)}{/each}
				<span class="group-label">Мрежа</span>
				{#if account.session && account.networks.length}
					<select
						class="switch"
						value={account.chosen?.id}
						onchange={(e) => account.choose((e.target as HTMLSelectElement).value)}
						aria-label="Мрежа"
						disabled={coder.busy}
					>
						{#each account.networks as n (n.id)}<option value={n.id}>{n.name}</option>{/each}
					</select>
				{/if}
				{#each team as n (n.id)}{@render link(n)}{/each}
			</nav>

			<div class="foot">
				<button
					class="plain item who"
					aria-current={screen === 'account' ? 'page' : undefined}
					onclick={() => (screen = 'account')}
				>
					<Icon name="user" size={18} />
					<span class="who-text">{account.session ? account.session.me.name : 'Вход'}</span>
				</button>
				<button
					class="plain item"
					aria-current={screen === 'about' ? 'page' : undefined}
					onclick={() => (screen = 'about')}
				>
					<Icon name="info" size={18} /><span>За Рояк</span>
				</button>
				<div class="now" aria-live="polite">
					{#if agent.installed === false}
						<button class="plain tone off" onclick={() => (skipped = false)}
							><i class="dot"></i>Компютърът не е включен</button
						>
					{:else if agent.offline}
						<span class="tone off"><i class="dot"></i>Агентът не отговаря</span>
					{:else if now}
						<span class="tone {now.tone}"
							><i class="dot" class:pulse={now.tone === 'computing'}></i>{now.title}</span
						>
						<span class="net">{network}</span>
					{/if}
				</div>
			</div>
		</aside>

		<main class="content" class:full={screen === 'agent'}>
			{#if screen === 'agent'}
				<Agent go={(s) => (screen = s)} />
			{:else}
				{#key screen}
					<div class="screen">
						{#if screen === 'overview'}
							<Overview />
						{:else if screen === 'activity'}
							<ActivityScreen />
						{:else if screen === 'computer'}
							<Computer />
						{:else if screen === 'settings'}
							<Settings />
						{:else if screen === 'jobs'}
							<Jobs go={(s) => (screen = s)} />
						{:else if screen === 'account'}
							<Account go={(s) => (screen = s)} />
						{:else}
							<About />
						{/if}
					</div>
				{/key}
			{/if}
		</main>
	</div>
{/if}

<style>
	.drag {
		position: fixed;
		inset: 0 0 auto 0;
		height: 44px;
		z-index: 10;
	}

	.boot {
		height: 100vh;
	}

	.app {
		display: grid;
		grid-template-columns: var(--sidebar) 1fr;
		height: 100vh;
	}

	.sidebar {
		display: flex;
		flex-direction: column;
		padding: 52px 12px 16px;
		background: var(--chrome);
		border-right: 1px solid var(--chrome-line);
	}

	.brand {
		position: relative;
		z-index: 11;
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 4px 10px 18px;
		font-size: 1.125rem;
		font-weight: 660;
		letter-spacing: -0.02em;
		font-variation-settings: 'SHRP' 60;
	}

	nav {
		display: grid;
		gap: 2px;
	}

	.group-label {
		padding: 14px 10px 4px;
		font-size: 0.72rem;
		font-weight: 600;
		color: var(--faint);
	}

	.group-label:first-child {
		padding-top: 0;
	}

	.switch {
		margin: 0 0 4px;
		min-height: 32px;
		padding: 4px 28px 4px 10px;
		font-size: var(--ui-small);
		font-weight: 600;
		background-color: var(--fill);
		border-color: var(--border);
	}

	.foot {
		margin-top: auto;
		display: grid;
		gap: 2px;
	}

	.who-text {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.busy,
	.ask {
		margin-left: auto;
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: var(--brand);
		animation: pulse 1.6s var(--ease) infinite alternate;
	}

	.ask {
		background: var(--bad);
	}

	.item {
		display: flex;
		align-items: center;
		justify-content: flex-start;
		width: 100%;
		gap: 10px;
		height: 34px;
		padding: 0 10px;
		border-radius: 8px;
		color: var(--muted);
		font-size: var(--ui-body);
		font-weight: 480;
		text-align: left;
		transition:
			background-color var(--fast) var(--ease),
			color var(--fast) var(--ease);
	}

	.item:hover {
		background: var(--fill);
		color: var(--text);
	}

	.item[aria-current='page'] {
		background: var(--fill-strong);
		color: var(--text);
		font-weight: 560;
	}

	.item[aria-current='page'] :global(svg) {
		color: var(--brand-ink);
	}

	.item:focus-visible {
		outline: 2px solid var(--brand-ink);
		outline-offset: -2px;
	}

	.now {
		margin-top: 6px;
		display: grid;
		gap: 2px;
		padding: 12px 10px 4px;
		border-top: 1px solid var(--chrome-line);
		font-size: var(--ui-small);
	}

	.tone {
		display: flex;
		align-items: center;
		gap: 8px;
		font-weight: 560;
	}

	.tone .dot {
		color: var(--faint);
	}

	.tone.computing .dot {
		color: var(--brand);
	}

	.tone.ready .dot {
		color: var(--ok);
	}

	.tone.off .dot {
		color: var(--bad);
	}

	.net {
		padding-left: 16px;
		color: var(--muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.content {
		max-width: none;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		height: 100vh;
	}

	.content.full {
		overflow: hidden;
	}

	.screen {
		max-width: var(--content-max);
		margin: 0 auto;
		padding: 48px 40px 56px;
		animation: enter var(--base) var(--ease);
	}

	@keyframes enter {
		from {
			opacity: 0;
			transform: translateY(6px);
		}
	}
</style>
