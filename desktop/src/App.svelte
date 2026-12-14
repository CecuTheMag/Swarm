<script lang="ts">
	import { onMount } from 'svelte';
	import Logo from '$web/lib/ui/Logo.svelte';
	import Icon, { type IconName } from '$web/lib/ui/Icon.svelte';
	import { agent } from './lib/agent.svelte';
	import { describe } from './lib/view';
	import { networkName } from './lib/network.svelte';
	import Overview from './screens/Overview.svelte';
	import ActivityScreen from './screens/Activity.svelte';
	import Computer from './screens/Computer.svelte';
	import Settings from './screens/Settings.svelte';
	import About from './screens/About.svelte';
	import Welcome from './screens/Welcome.svelte';

	type Screen = 'overview' | 'activity' | 'computer' | 'settings' | 'about';
	const nav: { id: Screen; label: string; icon: IconName }[] = [
		{ id: 'overview', label: 'Преглед', icon: 'home' },
		{ id: 'activity', label: 'Активност', icon: 'bolt' },
		{ id: 'computer', label: 'Компютърът', icon: 'chip' },
		{ id: 'settings', label: 'Настройки', icon: 'grid' },
		{ id: 'about', label: 'За Рояк', icon: 'info' }
	];
	let screen = $state<Screen>('overview');

	onMount(() => {
		agent.start();
		return () => agent.stop();
	});

	const welcome = $derived(agent.installed === false && !agent.busy);
	const now = $derived(agent.status ? describe(agent.status) : null);
	const network = $derived(
		agent.status ? networkName(agent.status.setup.url, agent.status.setup.network) : null
	);

	function key(e: KeyboardEvent) {
		// ⌘1–⌘5 move between the screens, as in a native app.
		if ((e.metaKey || e.ctrlKey) && /^[1-5]$/.test(e.key) && !welcome) {
			screen = nav[Number(e.key) - 1].id;
			e.preventDefault();
		}
	}
</script>

<svelte:window onkeydown={key} />

<div class="drag" data-tauri-drag-region></div>

{#if agent.installed === null}
	<div class="boot" aria-busy="true"></div>
{:else if welcome}
	<Welcome />
{:else}
	<div class="app">
		<aside class="sidebar">
			<div class="brand" data-tauri-drag-region>
				<Logo size={26} />
				<span>Рояк</span>
			</div>
			<nav aria-label="Раздели">
				{#each nav as n, i (n.id)}
					<button
						class="plain item"
						aria-current={screen === n.id ? 'page' : undefined}
						onclick={() => (screen = n.id)}
						title="{n.label} (⌘{i + 1})"
					>
						<Icon name={n.icon} size={18} />
						<span>{n.label}</span>
					</button>
				{/each}
			</nav>
			<div class="now" aria-live="polite">
				{#if agent.offline}
					<span class="tone off"><i class="dot"></i>Агентът не отговаря</span>
				{:else if now}
					<span class="tone {now.tone}"
						><i class="dot" class:pulse={now.tone === 'computing'}></i>{now.title}</span
					>
					<span class="net">{network}</span>
				{/if}
			</div>
		</aside>

		<main class="content">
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
					{:else}
						<About />
					{/if}
				</div>
			{/key}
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
		margin-top: auto;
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
