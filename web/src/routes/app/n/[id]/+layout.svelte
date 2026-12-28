<script lang="ts">
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import Icon from '#lib/ui/Icon.svelte';
	import { edgeFade } from '#lib/ui/interact.ts';
	import { CurrentNetwork, can, provideNetwork } from '#lib/console/networks.svelte.ts';
	import { consoleView } from '#lib/console/view.svelte.ts';
	import { flags } from '#lib/flags.svelte.ts';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	// A new network id (switching in the sidebar) loads that network.
	const current = $derived(new CurrentNetwork(page.params.id!));
	$effect(() => {
		void current.reload();
	});
	// Tabs read it through the context; the getter follows `current`.
	provideNetwork({
		get view() {
			return current.view;
		},
		get name() {
			return current.name;
		},
		get missing() {
			return current.missing;
		},
		get id() {
			return current.id;
		},
		reload: () => current.reload(),
		set: (v) => current.set(v)
	} as CurrentNetwork);

	const tabs = $derived.by(() => {
		const id = page.params.id!;
		const role = current.view?.role ?? 'viewer';
		const simple = [
			{ href: resolve('/app/n/[id]', { id }), label: 'Начало', show: true },
			{ href: resolve('/app/n/[id]/jobs', { id }), label: 'Задачи', show: true },
			{ href: resolve('/app/n/[id]/devices', { id }), label: 'Компютри', show: true },
			{ href: resolve('/app/n/[id]/members', { id }), label: 'Хора', show: true }
		];
		// Everything else (spec 0043): in the full view, and where an address leads to it.
		const more = [
			{ href: resolve('/app/n/[id]/occupancy', { id }), label: 'Заетост', show: true },
			{ href: resolve('/app/n/[id]/health', { id }), label: 'Здраве', show: !current.view?.public },
			{ href: resolve('/app/n/[id]/teams', { id }), label: 'Екипи', show: !current.view?.public },
			{ href: resolve('/app/n/[id]/schools', { id }), label: 'Училища', show: true },
			{ href: resolve('/app/n/[id]/programs', { id }), label: 'Програми', show: true },
			{ href: resolve('/app/n/[id]/rules', { id }), label: 'Правила', show: true },
			{ href: resolve('/app/n/[id]/changes', { id }), label: 'Промени', show: can(role, 'admin') },
			{ href: resolve('/app/n/[id]/api', { id }), label: 'API', show: can(role, 'admin') },
			{
				href: resolve('/app/n/[id]/resilience', { id }),
				label: 'Устойчивост',
				show: can(role, 'admin') && flags.on('chaos_panel')
			}
		].filter((t) => t.show);
		return [...simple, ...more.filter((t) => consoleView.full || isCurrent(t.href))];
	});
	/** A tab stays current on its own sub-pages (a job's page is under „Задачи“). */
	function isCurrent(href: string): boolean {
		const home = resolve('/app/n/[id]', { id: page.params.id! });
		const path = page.url.pathname;
		if (href === home) return path === home || path.startsWith(`${home}/start/`);
		return path === href || path.startsWith(`${href}/`);
	}
	void flags.load();
</script>

{#if page.url.pathname.endsWith('/live')}
	{#if current.view}{@render children()}{/if}
{:else if current.missing}
	<div class="card">
		<h1>Мрежата не е намерена</h1>
		<p class="muted">Може да е изтрита или да нямате достъп до нея.</p>
		<a class="button secondary" href={resolve('/app')}>Към мрежите</a>
	</div>
{:else if current.view}
	<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a query is added -->
	<a class="back" href={`${resolve('/app')}?all`}><Icon name="chevron" size={18} /> Мрежи</a>
	<header class="net-head">
		<div>
			<span class="eyebrow">{current.view.public ? 'Общата мрежа' : 'Мрежа'}</span>
			<h1 data-testid="network-title">{current.name}</h1>
		</div>
		<div class="head-badges">
			{#if current.view.paused}<span class="badge bad">на пауза</span>{/if}
			<span class="badge" class:live={current.view.devices_online > 0}>
				<span class="dot" class:pulse={current.view.devices_online > 0}></span>
				{current.view.devices_online} на линия
			</span>
		</div>
	</header>
	<nav class="tabs" aria-label="Раздели на мрежата" use:edgeFade>
		{#each tabs as t (t.href)}
			<a href={t.href} aria-current={isCurrent(t.href) ? 'page' : undefined}>{t.label}</a>
		{/each}
		<button
			type="button"
			class="more"
			aria-pressed={consoleView.full}
			onclick={() => consoleView.set(!consoleView.full)}
			data-testid="full-view"
		>
			{#if consoleView.full}
				По-малко
			{:else}
				<span class="wide">За напреднали</span><span class="narrow">Още</span>
			{/if}
		</button>
	</nav>
	{@render children()}
{/if}

<style>
	.net-head {
		display: flex;
		justify-content: space-between;
		align-items: flex-end;
		gap: var(--s-3);
		flex-wrap: wrap;
		margin-bottom: var(--s-4);
	}
	.net-head h1 {
		margin: 0;
		overflow-wrap: anywhere;
	}
	.head-badges {
		display: flex;
		gap: var(--s-2);
		flex-wrap: wrap;
	}
	.net-head h1 {
		letter-spacing: -0.04em;
	}
	/* Sections: words on a hairline; the current one stands on a bar of honey. */
	.tabs {
		display: flex;
		gap: 2px;
		overflow-x: auto;
		margin-bottom: var(--s-6);
		border-bottom: 1px solid var(--border);
		max-width: 100%;
		scrollbar-width: none;
	}
	.more {
		flex: none;
		margin-left: auto;
		padding: 10px 11px 12px;
		border: 0;
		background: none;
		box-shadow: none;
		color: var(--brand-ink);
		font-size: var(--text-sm);
		font-weight: 450;
	}
	.narrow {
		display: none;
	}
	.tabs a {
		position: relative;
		flex: none;
		padding: 10px 11px 12px;
		color: var(--muted);
		text-decoration: none;
		font-size: var(--text-sm);
		font-weight: 450;
		transition: color var(--fast) var(--ease);
	}
	.tabs a::after {
		content: '';
		position: absolute;
		left: 8px;
		right: 8px;
		bottom: -1px;
		height: 2px;
		border-radius: 2px 2px 0 0;
		background: var(--brand);
		box-shadow: 0 0 12px var(--brand-glow);
		transform: scaleX(0);
		transition: transform var(--base) var(--ease);
	}
	@media (hover: hover) {
		.tabs a:hover {
			color: var(--text);
		}
		.tabs a:hover::after {
			transform: scaleX(0.35);
			opacity: 0.5;
		}
	}
	.tabs a[aria-current='page'] {
		color: var(--text);
		font-weight: 560;
	}
	.tabs a[aria-current='page']::after {
		transform: none;
		opacity: 1;
	}
	.back {
		display: none;
	}

	/* Phones: a native screen with a back link, a large title, and the sections as a
	   bar that stays under the header while the page scrolls. */
	@media (max-width: 760px) {
		.back {
			display: inline-flex;
			align-items: center;
			gap: 2px;
			min-height: 44px;
			margin: calc(-1 * var(--s-3)) 0 0 -6px;
			color: var(--brand-ink);
			text-decoration: none;
			font-weight: 500;
		}
		.back :global(svg) {
			transform: scaleX(-1);
		}
		.net-head .eyebrow {
			display: none;
		}
		.net-head h1 {
			font-size: 2rem;
		}
		.tabs {
			position: sticky;
			top: calc(max(8px, env(safe-area-inset-top)) + 52px);
			z-index: 10;
			width: auto;
			margin: 0 calc(-1 * var(--gutter)) var(--s-4);
			padding: 2px var(--gutter) 0;
			border-radius: 0;
			background: color-mix(in srgb, var(--bg) 86%, transparent);
			-webkit-backdrop-filter: blur(16px);
			backdrop-filter: blur(16px);
			scroll-snap-type: x proximity;
		}
		.wide {
			display: none;
		}
		.narrow {
			display: inline;
		}
		.tabs a,
		.more {
			padding-inline: 8px;
		}
		.tabs a {
			scroll-snap-align: start;
			min-height: 40px;
			display: inline-flex;
			align-items: center;
		}
	}
</style>
