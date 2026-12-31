<script lang="ts">
	import { onMount } from 'svelte';
	import { onNavigate } from '$app/navigation';
	import { account } from '#lib/account.svelte.ts';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import '@fontsource-variable/geologica/shrp.css';
	import '@fontsource-variable/jetbrains-mono';
	import '@fontsource-variable/literata/wght-italic.css';
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import Logo from '#lib/ui/Logo.svelte';
	import TabBar from '#lib/ui/TabBar.svelte';
	import { crossFade } from '#lib/ui/page-change.ts';
	import HiveBackdrop from '#lib/ui/HiveBackdrop.svelte';
	import Bees from '#lib/ui/Bees.svelte';
	import Toasts from '#lib/ui/Toasts.svelte';
	import LanguageSwitch from '#lib/ui/LanguageSwitch.svelte';
	import ThemeSwitch from '#lib/ui/ThemeSwitch.svelte';
	import { theme } from '#lib/ui/theme.svelte.ts';
	import { greetConsole, hold, listenForKeys, secrets } from '#lib/ui/secrets.svelte.ts';
	import { magnetic } from '#lib/ui/interact.ts';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const links = $derived([
		{ href: resolve('/') + '#how', label: 'Как работи', path: null },
		{ href: resolve('/') + '#organisations', label: 'За организации', path: null },
		{ href: resolve('/verify'), label: 'Провери сам', path: '/verify' },
		{ href: resolve('/download'), label: 'Приложение', path: '/download' },
		account.me
			? { href: resolve('/app'), label: 'Моите мрежи', path: '/app' }
			: { href: resolve('/login'), label: 'Вход', path: '/login' }
	]);
	const here = (p: string | null) => (p && path.startsWith(p) ? 'page' : undefined);

	const path = $derived(page.url.pathname);
	// At work in the console the footer is only its links.
	const working = $derived(path.startsWith(resolve('/app')));
	// The projector page: dark, edge to edge, no footer.
	const stage = $derived(path.startsWith('/render/') || /^\/app\/n\/[^/]+\/live$/.test(path));

	// ---- The header: compact once the page scrolls, a honey thread for how far. ----
	let scrolled = $state(false);
	onMount(() => {
		const sync = () => (scrolled = scrollY > 12);
		sync();
		addEventListener('scroll', sync, { passive: true });
		return () => removeEventListener('scroll', sync);
	});

	// ---- A pill that glides under the link the pointer is on. ----
	let linksEl: HTMLUListElement | undefined = $state();
	let glide = $state<{ x: number; w: number; on: boolean }>({ x: 0, w: 0, on: false });
	function glideTo(e: PointerEvent) {
		const a = (e.target as HTMLElement).closest('a');
		if (!a || !linksEl) return;
		const box = linksEl.getBoundingClientRect();
		const r = a.getBoundingClientRect();
		glide = { x: r.left - box.left, w: r.width, on: true };
	}

	// ---- Secrets: the queen (seven taps on the mark), typed words, the footer's cell. ----
	let taps: number[] = [];
	let queen = $state(false);
	function tapMark() {
		const now = Date.now();
		taps = [...taps.filter((t) => now - t < 3000), now];
		if (taps.length >= 7) {
			taps = [];
			queen = true;
			setTimeout(() => (queen = false), 1500);
			const r = document.querySelector('.bar .brand')?.getBoundingClientRect();
			secrets.play('burst', r ? r.left + 20 : 40, r ? r.top + 20 : 40);
			secrets.reveal('queen');
		}
	}
	function findCell(e: MouseEvent) {
		secrets.play('burst', e.clientX, e.clientY);
		secrets.reveal('cell');
	}
	function drip(node: HTMLElement) {
		return hold(node, {
			done: () => {
				const r = node.getBoundingClientRect();
				secrets.play('burst', r.left + r.width / 2, r.top + r.height / 2);
				secrets.reveal('hold');
			}
		});
	}

	onMount(() => {
		void account.check().catch(() => null);
		theme.init();
		secrets.load();
		greetConsole();
		return listenForKeys();
	});
	$effect(() => {
		document.documentElement.classList.toggle('keeper', secrets.keeper);
	});

	// Page changes cross-fade where the browser supports View Transitions.
	onNavigate((navigation) => {
		if (!document.startViewTransition || matchMedia('(prefers-reduced-motion: reduce)').matches) {
			return;
		}
		return crossFade((update) => document.startViewTransition(update), navigation.complete);
	});

	const year = new Date().getFullYear();
	// The footer's comb: the seventh cell is the hidden one.
	const comb = Array.from({ length: 15 }, (_, i) => i);
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<title>Рояк · суперкомпютър от устройствата около нас</title>
</svelte:head>

<div class="app" class:theme-dark={stage} class:stage>
	<a class="skip" href="#content">Към съдържанието</a>
	<HiveBackdrop />

	<header class="bar" class:scrolled>
		<nav class="glass inner" aria-label="Основна навигация">
			<a class="brand" href={resolve('/')} aria-label="Рояк, начало" onclick={tapMark}>
				<Logo size={28} spin={queen} />
				<span class="word">Рояк</span>
			</a>

			<ul
				class="links"
				bind:this={linksEl}
				onpointerover={glideTo}
				onpointerleave={() => (glide = { ...glide, on: false })}
			>
				<li
					class="glide"
					class:on={glide.on}
					style:--gx="{glide.x}px"
					style:--gw="{glide.w}px"
					aria-hidden="true"
				></li>
				{#each links as link (link.href)}
					<li class:narrow-hide={link.path === '/verify'}>
						<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a #section is added -->
						<a href={link.href} aria-current={here(link.path)}>{link.label}</a>
					</li>
				{/each}
			</ul>

			<LanguageSwitch />
			<ThemeSwitch />
			<a class="button sm cta" href={resolve('/worker')} use:magnetic={0.18}>
				<span class="cta-dot" aria-hidden="true"></span>Включи се
			</a>
			<span class="thread" aria-hidden="true"></span>
		</nav>
	</header>

	<div id="content" class="content" tabindex="-1">
		{@render children()}
	</div>

	{#if !stage}
		<TabBar />
		<footer class="foot" class:working>
			<div class="foot-inner">
				{#if !working}
					<div class="statement">
						<p class="eyebrow">Отворен код · GPL-3.0</p>
						<p class="big">
							Изчисленията принадлежат <span class="serif honey-text">на всички</span>.
						</p>
					</div>
				{/if}

				<div class="cols">
					<div class="foot-brand">
						<a class="brand" href={resolve('/')} aria-label="Рояк, начало">
							<Logo size={24} />
							<span class="word">Рояк</span>
						</a>
						<p class="muted">
							Доброволен суперкомпютър в браузъра. Отворен код, без инсталиране, без профил за
							доброволците.
						</p>
					</div>
					<div class="col">
						<h2 class="col-head">Участвай</h2>
						<ul>
							<li><a href={resolve('/worker')}>Включи се</a></li>
							<li><a href={resolve('/join')}>Включи се с код</a></li>
							<li><a href={resolve('/download')}>Приложение за компютър</a></li>
							<li><a href={resolve('/selftest')}>Самопроверка</a></li>
							<li><a href={resolve('/verify')}>Провери сам</a></li>
						</ul>
					</div>
					<div class="col">
						<h2 class="col-head">Организации</h2>
						<ul>
							<li><a href={resolve('/app')}>Моите мрежи</a></li>
							<li><a href={resolve('/guide')}>Ръководство</a></li>
							<li><a href={resolve('/docs/api')}>Програмен интерфейс</a></li>
							<li><a href={resolve('/privacy')}>Поверителност</a></li>
							<li>
								<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a #section is added -->
								<a href={resolve('/') + '#safety'}>Безопасност</a>
							</li>
						</ul>
					</div>
				</div>

				<!-- The wordmark: hold it until the honey runs. -->
				{#if !working}
					<div class="wordmark" use:drip aria-hidden="true">
						<span class="giant">РОЯК</span>
						<span class="giant fill">РОЯК</span>
					</div>
				{/if}

				<div class="legal">
					<span>© {year} Рояк · GPL-3.0</span>
					<span class="comb" aria-hidden="true">
						{#each comb as i (i)}
							{#if i === 6}
								<button
									class="cell hidden-cell"
									tabindex="-1"
									onclick={findCell}
									aria-label="Клетка"
								></button>
							{:else}
								<span class="cell"></span>
							{/if}
						{/each}
					</span>
					{#if secrets.found.length > 0}
						<span class="found mono" title="Открити тайни на кошера">
							{secrets.keeper ? 'Пазител на кошера' : `тайни ${secrets.found.length}/6`}
						</span>
					{/if}
				</div>
			</div>
		</footer>
	{/if}

	<Bees />
	<Toasts />
</div>

<style>
	.app {
		min-height: 100dvh;
		display: flex;
		flex-direction: column;
	}
	.content {
		flex: 1;
		display: flex;
		flex-direction: column;
		outline: none;
	}
	.content > :global(main) {
		flex: 1;
		width: 100%;
	}

	/* ---------- Header ---------- */
	.bar {
		position: sticky;
		top: 0;
		z-index: 50;
		padding: 12px var(--gutter) 0;
		padding-top: max(12px, env(safe-area-inset-top));
		view-transition-name: header;
	}
	.inner {
		position: relative;
		max-width: var(--page);
		margin: 0 auto;
		display: flex;
		align-items: center;
		gap: var(--s-3);
		padding: 7px 7px 7px 16px;
		border-radius: var(--pill);
		transition:
			max-width var(--slow) var(--ease),
			background-color var(--base) var(--ease),
			box-shadow var(--base) var(--ease);
	}
	.scrolled .inner {
		max-width: min(var(--page), 1060px);
		background: var(--glass-strong);
		box-shadow:
			inset 0 1px 0 var(--glass-highlight),
			var(--shadow-lg);
	}
	.brand {
		display: inline-flex;
		align-items: center;
		gap: 10px;
		color: var(--text);
		text-decoration: none;
		margin-right: auto;
		-webkit-tap-highlight-color: transparent;
	}
	.word {
		font-family: var(--font-display);
		font-weight: 680;
		font-size: 1.1875rem;
		letter-spacing: -0.035em;
		font-variation-settings: 'SHRP' 100;
	}
	.links {
		position: relative;
		display: flex;
		gap: 2px;
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.glide {
		position: absolute;
		top: 0;
		bottom: 0;
		left: 0;
		width: var(--gw);
		translate: var(--gx) 0;
		border-radius: var(--pill);
		background: var(--fill-strong);
		opacity: 0;
		transition:
			translate 380ms var(--ease),
			width 380ms var(--ease),
			opacity var(--base) var(--ease);
		pointer-events: none;
	}
	.glide.on {
		opacity: 1;
	}
	.links a {
		position: relative;
		display: block;
		padding: 8px 14px;
		white-space: nowrap;
		border-radius: var(--pill);
		color: var(--muted);
		text-decoration: none;
		font-size: var(--text-sm);
		font-weight: 450;
		transition: color var(--fast) var(--ease);
	}
	@media (hover: hover) {
		.links a:hover {
			color: var(--text);
		}
	}
	.links a[aria-current='page'] {
		color: var(--text);
	}
	/* The current page: a honey cell under the link. */
	.links a[aria-current='page']::after {
		content: '';
		position: absolute;
		left: 50%;
		bottom: 1px;
		width: 6px;
		height: 6.9px;
		translate: -50% 0;
		clip-path: var(--hex);
		background: var(--brand);
	}
	.cta {
		gap: 8px;
	}
	.cta-dot {
		width: 7px;
		height: 8.1px;
		clip-path: var(--hex);
		background: var(--on-brand);
		opacity: 0.75;
	}
	/* How far down the page: a honey thread along the bottom of the pill. */
	.thread {
		position: absolute;
		left: 22px;
		right: 22px;
		bottom: -1px;
		height: 1.5px;
		border-radius: 2px;
		background: linear-gradient(90deg, transparent, var(--brand), var(--brand-strong));
		transform-origin: left;
		transform: scaleX(0);
		opacity: 0;
		pointer-events: none;
	}
	@supports (animation-timeline: scroll()) {
		.scrolled .thread {
			opacity: 1;
			animation: thread linear both;
			animation-timeline: scroll(root);
		}
	}
	@keyframes thread {
		to {
			transform: scaleX(1);
		}
	}

	/* ---------- Phone: the tab bar navigates; the header keeps the mark and the theme ---------- */
	@media (max-width: 1080px) {
		.links .narrow-hide {
			display: none;
		}
	}
	@media (max-width: 760px) {
		.links,
		.cta {
			display: none;
		}
		.bar {
			padding: max(8px, env(safe-area-inset-top)) var(--gutter) 0;
		}
		.inner {
			padding: 5px 6px 5px 14px;
			min-height: 48px;
		}
		.scrolled .inner {
			max-width: var(--page);
		}
		.word {
			font-size: 1.125rem;
		}
		/* Room for the floating tab bar and the home indicator. */
		.content {
			padding-bottom: calc(92px + env(safe-area-inset-bottom));
		}
		.foot {
			display: none;
		}
	}

	/* ---------- Footer ---------- */
	.foot {
		position: relative;
		margin-top: var(--s-9);
		padding: 0 var(--gutter) max(var(--s-5), env(safe-area-inset-bottom));
		overflow: hidden;
	}
	.foot-inner {
		max-width: var(--page);
		margin: 0 auto;
		padding-top: var(--s-8);
		border-top: 1px solid var(--border);
		display: grid;
		gap: var(--s-7);
	}
	.foot.working {
		margin-top: var(--s-6);
	}
	.foot.working .foot-inner {
		padding-top: var(--s-6);
		gap: var(--s-6);
	}
	.statement .big {
		margin: 0;
		max-width: 16ch;
		font-family: var(--font-display);
		font-size: clamp(2rem, 1.2rem + 3vw, 3.5rem);
		font-weight: 600;
		line-height: 1.04;
		letter-spacing: -0.04em;
		font-variation-settings: 'SHRP' 60;
	}
	.cols {
		/* Above the wordmark, whose tall letters reach over the last links. */
		position: relative;
		z-index: 1;
		display: grid;
		grid-template-columns: 1.6fr 1fr 1fr;
		gap: var(--s-6);
	}
	.foot-brand p {
		margin-top: var(--s-3);
		max-width: 38ch;
		font-size: var(--text-sm);
	}
	.col-head {
		margin: 0 0 var(--s-3);
		font-family: var(--font-mono);
		font-size: 0.75rem;
		font-weight: 500;
		letter-spacing: 0.12em;
		text-transform: uppercase;
		color: var(--faint);
	}
	.col ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 10px;
		font-size: var(--text-sm);
	}
	.col a {
		color: var(--muted);
		text-decoration: none;
		background: linear-gradient(var(--brand), var(--brand)) 0 100% / 0 1px no-repeat;
		transition:
			color var(--fast) var(--ease),
			background-size var(--base) var(--ease);
	}
	@media (hover: hover) {
		.col a:hover {
			color: var(--text);
			background-size: 100% 1px;
		}
	}

	/* The wordmark: an outline, and under it the same letters in honey, filled while held. */
	.wordmark {
		--hold: 0;
		position: relative;
		margin: 0 calc(-1 * var(--gutter)) calc(-1 * var(--s-5));
		text-align: center;
		user-select: none;
		-webkit-user-select: none;
		-webkit-touch-callout: none;
		cursor: grab;
		touch-action: manipulation;
	}
	.giant {
		display: block;
		font-family: var(--font-display);
		font-size: clamp(5rem, 22vw, 19rem);
		font-weight: 800;
		line-height: 0.82;
		letter-spacing: -0.06em;
		font-variation-settings: 'SHRP' 100;
		color: transparent;
		background: linear-gradient(
			180deg,
			color-mix(in srgb, var(--brand) 16%, transparent),
			color-mix(in srgb, var(--brand) 4%, transparent) 70%,
			transparent 92%
		);
		-webkit-background-clip: text;
		background-clip: text;
	}
	.giant.fill {
		position: absolute;
		inset: 0;
		background: linear-gradient(180deg, var(--brand-strong), var(--brand) 40%, var(--brand-deep));
		-webkit-background-clip: text;
		background-clip: text;
		clip-path: inset(calc((1 - var(--hold)) * 100%) 0 0 0);
		filter: drop-shadow(0 0 30px var(--brand-glow));
	}
	.legal {
		position: relative;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--s-4);
		flex-wrap: wrap;
		padding-top: var(--s-4);
		border-top: 1px solid var(--border);
		color: var(--faint);
		font-family: var(--font-mono);
		font-size: 0.75rem;
		letter-spacing: 0.02em;
	}
	.comb {
		display: flex;
		gap: 3px;
	}
	.cell {
		display: block;
		width: 11px;
		height: 12.7px;
		clip-path: var(--hex);
		background: var(--fill-strong);
	}
	/* Almost the same as its neighbours. Almost. */
	.hidden-cell {
		min-height: 0;
		padding: 0;
		border: 0;
		border-radius: 0;
		box-shadow: none;
		background: color-mix(in srgb, var(--brand) 16%, var(--fill-strong));
		cursor: default;
	}
	.hidden-cell::after {
		display: none;
	}
	@media (hover: hover) {
		.hidden-cell:hover {
			background: var(--brand);
			box-shadow: none;
		}
	}
	.found {
		color: var(--brand-ink);
	}
	@media (max-width: 900px) {
		.cols {
			grid-template-columns: 1fr 1fr;
		}
		.foot-brand {
			grid-column: 1 / -1;
		}
	}

	/* ---------- Projector ---------- */
	.stage .bar {
		padding-top: 8px;
	}
	.stage .inner {
		max-width: min(1800px, 100%);
	}
</style>
