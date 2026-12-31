<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { unitsPerSecond, caughtDevices } from '#lib/dashboard/state.ts';
	import type { LiveDashboard } from '#lib/dashboard/live.svelte.ts';
	import LiveHive from '#lib/ui/LiveHive.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import { magnetic } from '#lib/ui/interact.ts';
	import { rate as rateFormat, total } from '#lib/ui/format.ts';
	import type { PlatformStats } from '#lib/protocol/PlatformStats.ts';

	// The network as it is right now: every cell of the hive is a connected device.
	let { live }: { live: LiveDashboard } = $props();

	// When no device is online, the hero shows what the swarm has done so far instead of
	// a row of zeros.
	let totals = $state<PlatformStats | null>(null);
	onMount(async () => {
		try {
			const res = await fetch('/api/stats');
			if (res.ok) totals = await res.json();
		} catch {
			// The live counters stay; nothing else depends on the totals.
		}
	});

	const workers = $derived(Object.values(live.state.workers));
	const devices = $derived(workers.length);
	const caught = $derived(new Set(caughtDevices(live.state, live.now).map((c) => c.worker.id)));
	const rate = $derived(unitsPerSecond(live.state, live.now));
	const devicesText = (n: number) => (n === 1 ? '1 устройство' : `${n} устройства`);
	const quiet = $derived(devices === 0 && totals !== null && totals.units_decided > 0);
	const statusText = $derived(
		live.connected
			? devices > 0
				? `${devicesText(devices)} в мрежата сега`
				: 'Мрежата е на линия'
			: 'Свързване с мрежата…'
	);

	// A clock on the instrument: the hive is live, and so is the panel.
	let clock = $state('');
	onMount(() => {
		const tick = () =>
			(clock = new Date().toLocaleTimeString('bg-BG', {
				hour: '2-digit',
				minute: '2-digit',
				second: '2-digit'
			}));
		tick();
		const id = setInterval(tick, 1000);
		return () => clearInterval(id);
	});
</script>

<!-- ============ Hero ============ -->
<section class="hero">
	<div class="hero-copy">
		<span class="badge live tnum copy-status" data-testid="home-live">
			<span class="dot pulse"></span>
			{statusText}
		</span>
		<h1 class="display">
			Суперкомпютър от устройствата <span class="serif honey-text accent">около нас</span>.
		</h1>
		<p class="lead">
			Рояк събира свободната мощ на телефони и компютри. С нея едно училище прави седмичното си
			разписание, превръща записи в текст и обучава невронни мрежи. Включвате се с едно докосване,
			без инсталиране.
		</p>
		<div class="actions">
			<a class="button lg primary" href={resolve('/worker')} use:magnetic>
				Включи това устройство <Icon name="arrow" size={18} />
			</a>
			<a class="button lg secondary" href="#organisations">За организации</a>
		</div>
		<p class="tech mono">
			<span>WebGPU</span><i></i><span>WebAssembly</span><i></i><span>без инсталиране</span>
		</p>
	</div>

	<figure class="hero-visual glass">
		<div class="panel-head mono" aria-hidden="true">
			<span><span class="rec"></span>Жива мрежа</span>
			<span class="tnum">{clock}</span>
		</div>
		<div class="hive-wrap"><LiveHive {workers} {caught} /></div>
		<span class="tick tl" aria-hidden="true"></span>
		<span class="tick tr" aria-hidden="true"></span>
		<!-- Phones: the status sits on the field itself (the copy's badge is hidden). -->
		<span class="badge live tnum field-status">
			<span class="dot pulse"></span>
			{live.connected ? 'На живо' : 'Свързване…'}
		</span>
		<figcaption class="hero-card">
			{#if quiet && totals}
				<div class="hero-stat">
					<span class="num" data-testid="home-total-units">{total(totals.units_decided)}</span>
					<span class="muted">проверени части досега</span>
				</div>
				<div class="hero-stat">
					<span class="num">{total(totals.devices)}</span>
					<span class="muted">
						устройства са помагали · <a href={resolve('/worker')}>включете своето</a>
					</span>
				</div>
			{:else}
				<div class="hero-stat">
					<span class="num" data-testid="home-devices">{devices}</span>
					<span class="muted">{devices === 1 ? 'устройство' : 'устройства'} на линия</span>
				</div>
				<div class="hero-stat">
					<span class="num">{rate > 0 ? rateFormat(rate) : '—'}</span>
					<span class="muted">изчислени части в секунда</span>
				</div>
			{/if}
			<ul class="legend mono" aria-label="Легенда">
				<li><i class="k gpu"></i>видеокарта</li>
				<li><i class="k cpu"></i>процесор</li>
				<li><i class="k srv"></i>сървър</li>
				<li><i class="k bad"></i>измамник</li>
			</ul>
		</figcaption>
	</figure>
</section>

<style>
	/* ================= Hero ================= */
	.hero {
		display: grid;
		gap: var(--s-7);
		align-items: center;
		grid-template-columns: minmax(0, 1.08fr) minmax(0, 1fr);
		padding: var(--s-7) 0 var(--s-8);
		min-height: min(78svh, 760px);
	}
	.hero-copy > * {
		animation: rise var(--slower) var(--ease) both;
	}
	.hero-copy > :nth-child(2) {
		animation-delay: 80ms;
	}
	.hero-copy > :nth-child(3) {
		animation-delay: 160ms;
	}
	.hero-copy > :nth-child(4) {
		animation-delay: 240ms;
	}
	.hero-copy > :nth-child(5) {
		animation-delay: 320ms;
	}
	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(18px);
			filter: blur(8px);
		}
	}
	.hero-copy {
		container-type: inline-size;
	}
	/* Sized to its column: „Суперкомпютър“ is about 9 em wide and must never break. */
	.display {
		font-size: min(4.35rem, 10.4cqi);
		line-height: 0.98;
		letter-spacing: -0.045em;
		font-weight: 650;
		margin: var(--s-5) 0 var(--s-5);
	}
	.accent {
		font-weight: 520;
		letter-spacing: -0.035em;
		padding-right: 0.06em;
	}
	.lead {
		font-size: clamp(1.0625rem, 1rem + 0.4vw, 1.3rem);
		line-height: 1.55;
		color: var(--muted);
		max-width: 33em;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-3);
		margin-top: var(--s-6);
	}
	.tech {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 10px;
		margin: var(--s-5) 0 0;
		color: var(--faint);
		font-size: 0.75rem;
		letter-spacing: 0.08em;
		text-transform: uppercase;
	}
	.tech i {
		width: 5.2px;
		height: 6px;
		clip-path: var(--hex);
		background: var(--brand);
		opacity: 0.7;
	}
	/* The instrument: a glass panel with corner marks, a live clock, and the hive. */
	.hero-visual {
		position: relative;
		margin: 0;
		aspect-ratio: 5 / 4.4;
		border-radius: var(--radius-xl);
		overflow: hidden;
		animation: rise var(--slower) var(--ease) 140ms both;
		background:
			radial-gradient(
				70% 60% at 50% 40%,
				color-mix(in srgb, var(--brand) 7%, transparent),
				transparent 70%
			),
			var(--glass);
	}
	.panel-head {
		position: absolute;
		z-index: 2;
		top: 20px;
		left: 34px;
		right: 34px;
		display: flex;
		justify-content: space-between;
		color: var(--faint);
		font-size: 0.6875rem;
		letter-spacing: 0.12em;
		text-transform: uppercase;
		pointer-events: none;
	}
	.panel-head > span:first-child {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		color: var(--brand-ink);
	}
	.rec {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--bad);
		box-shadow: 0 0 10px var(--bad);
		animation: blink 1.6s steps(2, start) infinite;
	}
	@keyframes blink {
		to {
			opacity: 0.25;
		}
	}
	.tick {
		position: absolute;
		z-index: 2;
		width: 14px;
		height: 14px;
		border: 0 solid color-mix(in srgb, var(--brand) 60%, transparent);
		pointer-events: none;
	}
	.tl {
		top: 10px;
		left: 10px;
		border-top-width: 1.5px;
		border-left-width: 1.5px;
		border-top-left-radius: 6px;
	}
	.tr {
		top: 10px;
		right: 10px;
		border-top-width: 1.5px;
		border-right-width: 1.5px;
		border-top-right-radius: 6px;
	}
	.hive-wrap {
		position: absolute;
		inset: 0;
		mask-image: radial-gradient(90% 85% at 50% 40%, #000 50%, transparent 100%);
	}
	.hero-card {
		position: absolute;
		left: var(--s-4);
		right: var(--s-4);
		bottom: var(--s-4);
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--s-3) var(--s-4);
		padding: var(--s-4) var(--s-5);
		border-radius: var(--radius);
		background: var(--glass-strong);
		border: 1px solid var(--glass-border);
		box-shadow:
			inset 0 1px 0 var(--glass-highlight),
			var(--shadow-sm);
		-webkit-backdrop-filter: blur(16px);
		backdrop-filter: blur(16px);
	}
	.hero-stat {
		display: grid;
		gap: 2px;
		min-width: 0;
		font-size: var(--text-xs);
	}
	.num {
		font-family: var(--font-display);
		font-size: clamp(1.7rem, 1.2rem + 1.5vw, 2.4rem);
		font-weight: 600;
		letter-spacing: -0.045em;
		font-variant-numeric: tabular-nums;
		line-height: 1.05;
		font-variation-settings: 'SHRP' 60;
	}
	.legend {
		grid-column: 1 / -1;
		display: flex;
		flex-wrap: wrap;
		gap: 6px 16px;
		margin: 0;
		padding: var(--s-3) 0 0;
		border-top: 1px solid var(--border);
		list-style: none;
		color: var(--faint);
		font-size: 0.6875rem;
		letter-spacing: 0.04em;
	}
	.legend li {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.k {
		width: 9px;
		height: 10.4px;
		clip-path: var(--hex);
	}
	.k.gpu {
		background: var(--brand);
	}
	.k.cpu {
		background: color-mix(in srgb, var(--brand) 40%, transparent);
	}
	.k.srv {
		background: color-mix(in srgb, var(--muted) 45%, transparent);
	}
	.k.bad {
		background: var(--bad);
	}
	.field-status {
		display: none;
	}
	/* ================= Narrow screens ================= */
	@media (max-width: 1040px) {
		.hero {
			grid-template-columns: 1fr;
			gap: var(--s-6);
			padding-top: var(--s-5);
			min-height: 0;
		}
		.hero-visual {
			aspect-ratio: 4 / 3;
		}
	}
	/* ================= Phones: „Рояк в джоба“ (docs/design/design-system.md) ================= */
	@media (max-width: 760px) {
		/* The swarm is the screen: the live field first, edge to edge. */
		.hero {
			display: flex;
			flex-direction: column;
			align-items: stretch;
			gap: var(--s-5);
			padding: 0;
		}
		.hero-visual {
			order: -1;
			aspect-ratio: auto;
			height: min(60svh, 500px);
			margin: calc(-1 * var(--s-6)) calc(-1 * var(--gutter)) 0;
			padding-top: 60px;
			border-radius: 0 0 var(--radius-xl) var(--radius-xl);
			border-top: 0;
			border-left: 0;
			border-right: 0;
		}
		.panel-head,
		.tick {
			display: none;
		}
		.hive-wrap {
			mask-image: linear-gradient(transparent 4%, #000 22%, #000 70%, transparent 100%);
		}
		.copy-status {
			display: none;
		}
		.field-status {
			display: inline-flex;
			position: absolute;
			top: 74px;
			left: var(--gutter);
			background: var(--glass-strong);
			border: 1px solid var(--glass-border);
			-webkit-backdrop-filter: blur(12px);
			backdrop-filter: blur(12px);
		}
		.hero-card {
			left: var(--gutter);
			right: var(--gutter);
			bottom: var(--s-4);
			padding: var(--s-4);
			gap: var(--s-3);
		}
		.legend {
			display: none;
		}
		/* Two numbers side by side on a narrow phone: "167,5 хил." must fit half the card. */
		.num {
			font-size: min(2.5rem, 7vw);
		}
		.display {
			font-size: min(2.3rem, 10.4cqi);
			margin: var(--s-2) 0 var(--s-3);
		}
		.lead {
			font-size: var(--text-md);
			margin: 0;
		}
		.tech {
			display: none;
		}
		.actions {
			margin-top: var(--s-5);
			display: grid;
			gap: var(--s-2);
		}
		.actions .button {
			width: 100%;
		}
		.actions .secondary {
			background: transparent;
			border-color: transparent;
			box-shadow: none;
			color: var(--brand-ink);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.hero-copy > *,
		.hero-visual {
			animation: none;
		}
	}
</style>
