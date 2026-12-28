<script lang="ts">
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { account } from '#lib/account.svelte.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import { haptic } from '#lib/ui/interact.ts';
	import { hold, secrets } from '#lib/ui/secrets.svelte.ts';

	// The phone's navigation (docs/design/design-system.md, „Рояк в джоба“): three places, the
	// middle one the product's single action, raised where the thumb rests. Hidden from
	// 761 px up, where the header carries the navigation. A honey light glides to the
	// current place; the raised cell has a slowly turning ring and a secret if held.

	const path = $derived(page.url.pathname);
	const home = $derived(path === resolve('/'));
	const join = $derived(path.startsWith(resolve('/worker')) || path.startsWith(resolve('/join')));
	const signedIn = $derived(account.me !== null);
	const accountHere = $derived(
		['/app', '/login', '/invite'].some((p) => path.startsWith(p)) ? 'page' : undefined
	);
	/** Which of the three is current, for the gliding light: 0, 1, 2, or none. */
	const at = $derived(home ? 0 : join ? 1 : accountHere ? 2 : -1);

	function honey(node: HTMLElement) {
		return hold(node, {
			ms: 1200,
			done: () => {
				haptic([10, 40, 10, 40, 30]);
				const r = node.getBoundingClientRect();
				secrets.play('burst', r.left + r.width / 2, r.top + r.height / 2);
				secrets.reveal('hold');
			}
		});
	}
</script>

<nav class="tabbar" aria-label="Основни раздели" style:--at={at}>
	<span class="light" class:off={at < 0 || at === 1} aria-hidden="true"></span>
	<a
		href={resolve('/')}
		aria-current={home ? 'page' : undefined}
		data-testid="tab-home"
		onclick={() => haptic()}
	>
		<Icon name="home" size={24} />
		<span>Начало</span>
	</a>
	<a
		class="join"
		href={resolve('/worker')}
		aria-current={join ? 'page' : undefined}
		data-testid="tab-join"
		onclick={() => haptic(12)}
		use:honey
	>
		<span class="hex" aria-hidden="true">
			<svg class="ring" viewBox="0 0 64 64">
				<path d="M32 1.5l26.4 15.25v30.5L32 62.5 5.6 47.25v-30.5z" pathLength="100" />
			</svg>
			<svg class="cell" viewBox="0 0 64 64">
				<defs>
					<linearGradient id="tab-honey" x1="0" y1="0" x2="0.3" y2="1">
						<stop offset="0" style:stop-color="var(--brand-strong)" />
						<stop offset="1" style:stop-color="var(--brand-deep)" />
					</linearGradient>
				</defs>
				<path d="M32 6l22.5 13v26L32 58 9.5 45V19z" fill="url(#tab-honey)" />
				<!-- Honey rising while the cell is held. -->
				<clipPath id="tab-clip"><path d="M32 6l22.5 13v26L32 58 9.5 45V19z" /></clipPath>
				<rect class="fill" x="0" y="0" width="64" height="64" clip-path="url(#tab-clip)" />
			</svg>
			<Icon name="power" size={26} />
		</span>
		<span>Включи се</span>
	</a>
	{#if signedIn}
		<a
			href={resolve('/app')}
			aria-current={accountHere}
			data-testid="tab-account"
			onclick={() => haptic()}
		>
			<Icon name="grid" size={24} />
			<span>Моите мрежи</span>
		</a>
	{:else}
		<a
			href={resolve('/login')}
			aria-current={accountHere}
			data-testid="tab-account"
			onclick={() => haptic()}
		>
			<Icon name="user" size={24} />
			<span>Вход</span>
		</a>
	{/if}
</nav>

<style>
	.tabbar {
		display: none;
	}

	@media (max-width: 760px) {
		.tabbar {
			position: fixed;
			z-index: 60;
			left: max(12px, env(safe-area-inset-left));
			right: max(12px, env(safe-area-inset-right));
			bottom: max(10px, env(safe-area-inset-bottom));
			display: grid;
			grid-template-columns: repeat(3, minmax(0, 1fr));
			align-items: end;
			height: 66px;
			padding: 0 6px;
			border-radius: 26px;
			background: var(--glass-strong);
			border: 1px solid var(--glass-border);
			box-shadow:
				inset 0 1px 0 var(--glass-highlight),
				0 14px 36px -12px var(--shade),
				0 0 0 0.5px color-mix(in srgb, var(--brand) 18%, transparent);
			-webkit-backdrop-filter: blur(var(--glass-blur)) saturate(170%);
			backdrop-filter: blur(var(--glass-blur)) saturate(170%);
			view-transition-name: tabbar;
		}
	}

	@media (prefers-reduced-transparency: reduce) {
		.tabbar {
			background: var(--bg-elevated);
		}
	}

	/* A pool of honey light under the current place, gliding between them. */
	.light {
		position: absolute;
		top: 7px;
		bottom: 7px;
		left: 6px;
		width: calc((100% - 12px) / 3);
		translate: calc(var(--at) * 100%) 0;
		border-radius: 20px;
		background:
			radial-gradient(
				60% 90% at 50% 100%,
				color-mix(in srgb, var(--brand) 26%, transparent),
				transparent 75%
			),
			var(--brand-soft);
		transition:
			translate 520ms var(--spring),
			opacity var(--base) var(--ease);
		pointer-events: none;
	}
	.light.off {
		opacity: 0;
	}

	a {
		position: relative;
		display: grid;
		justify-items: center;
		align-content: center;
		gap: 3px;
		height: 66px;
		color: var(--muted);
		text-decoration: none;
		font-size: 0.6875rem;
		font-weight: 560;
		letter-spacing: 0.01em;
		-webkit-tap-highlight-color: transparent;
		-webkit-touch-callout: none;
		user-select: none;
		-webkit-user-select: none;
		transition:
			color var(--fast) var(--ease),
			transform var(--press) var(--ease);
	}
	a:active {
		transform: scale(0.92);
	}
	a[aria-current='page'] {
		color: var(--brand-ink);
	}
	a[aria-current='page'] > :global(svg) {
		animation: hop 520ms var(--spring);
	}
	@keyframes hop {
		40% {
			transform: translateY(-3px);
		}
	}
	a:focus-visible {
		outline-offset: -4px;
		border-radius: 20px;
	}

	/* The product's one action: a raised hexagon, like a cell of the logo. */
	.join {
		--hold: 0;
		align-content: end;
		padding-bottom: 9px;
		color: var(--text);
	}
	.hex {
		position: relative;
		display: grid;
		place-items: center;
		width: 64px;
		height: 64px;
		margin-top: -30px;
		color: var(--on-brand);
	}
	.hex svg {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		overflow: visible;
	}
	.cell {
		filter: drop-shadow(0 10px 16px var(--brand-glow));
		transition: transform 500ms var(--spring);
	}
	.join:active .cell {
		transform: scale(0.94);
	}
	.cell .fill {
		fill: rgb(255 255 255 / 0.35);
		transform-origin: 50% 100%;
		transform: scaleY(var(--hold));
	}
	/* A ring of honey running round the cell, slowly, like a bee on patrol. */
	.ring path {
		fill: none;
		stroke: var(--brand);
		stroke-width: 1.6;
		stroke-linejoin: round;
		stroke-dasharray: 18 82;
		opacity: 0.85;
		animation: patrol 6s linear infinite;
	}
	@keyframes patrol {
		to {
			stroke-dashoffset: -100;
		}
	}
	/* The glyph sits over the hexagon drawn behind it. */
	.hex > :global(svg:last-child) {
		position: relative;
	}
	.join[aria-current='page'] {
		color: var(--brand-ink);
	}
	.join[aria-current='page'] .ring path {
		stroke-dasharray: 100 0;
		opacity: 0.5;
	}
</style>
