<script lang="ts">
	// Bars over time, drawn here: a value per bar, a few quiet guide lines, labels under
	// some bars, and the value of the bar under the pointer.
	import type { Bar } from '../view';

	let {
		bars,
		value,
		format,
		label,
		tick
	}: {
		bars: Bar[];
		value: (b: Bar) => number;
		format: (v: number) => string;
		/** The bar's time, for its tooltip. */
		label: (b: Bar) => string;
		/** The label under a bar, or null for none. */
		tick: (b: Bar, i: number) => string | null;
	} = $props();

	const W = 800;
	const H = 220;
	const PAD_TOP = 14;
	const values = $derived(bars.map(value));
	const max = $derived(nice(Math.max(1, ...values)));
	const step = $derived(W / bars.length);
	const gap = $derived(Math.min(6, step * 0.28));
	let hover = $state<number | null>(null);

	/** A round top for the scale: 1, 2, 2.5 or 5 times a power of ten. */
	function nice(v: number) {
		const p = 10 ** Math.floor(Math.log10(v));
		return ([1, 2, 2.5, 5, 10].find((m) => m * p >= v) ?? 10) * p;
	}

	const y = (v: number) => H - (v / max) * (H - PAD_TOP);

	function move(e: PointerEvent) {
		const r = (e.currentTarget as SVGElement).getBoundingClientRect();
		const i = Math.floor(((e.clientX - r.left) / r.width) * bars.length);
		hover = i >= 0 && i < bars.length ? i : null;
	}
</script>

<figure class="chart">
	<div class="plot">
		<svg
			viewBox="0 0 {W} {H}"
			preserveAspectRatio="none"
			onpointermove={move}
			onpointerleave={() => (hover = null)}
			role="img"
			aria-label="Графика"
		>
			{#each [0.5, 1] as f (f)}
				<line x1="0" x2={W} y1={y(max * f)} y2={y(max * f)} class="guide" />
			{/each}
			<line x1="0" x2={W} y1={H - 0.5} y2={H - 0.5} class="base" />
			{#each bars as b, i (b.at)}
				{@const v = values[i]}
				{#if v > 0}
					<rect
						x={i * step + gap / 2}
						y={y(v)}
						width={step - gap}
						height={H - y(v)}
						rx={Math.min(3, (step - gap) / 2)}
						class="bar"
						class:on={hover === i}
						class:dim={hover !== null && hover !== i}
					/>
				{/if}
			{/each}
		</svg>
		<div class="scale tnum" aria-hidden="true">
			<span style:top="{(y(max) / H) * 100}%">{format(max)}</span>
			<span style:top="{(y(max / 2) / H) * 100}%">{format(max / 2)}</span>
		</div>
		{#if hover !== null}
			<div
				class="tip tnum"
				style:left="{((hover + 0.5) / bars.length) * 100}%"
				style:top="{(y(values[hover]) / H) * 100}%"
			>
				<b>{format(values[hover])}</b>
				<span>{label(bars[hover])}</span>
			</div>
		{/if}
	</div>
	<div class="ticks tnum" aria-hidden="true">
		{#each bars as b, i (b.at)}
			{@const t = tick(b, i)}
			{#if t}<span style:left="{((i + 0.5) / bars.length) * 100}%">{t}</span>{/if}
		{/each}
	</div>
</figure>

<style>
	.chart {
		margin: 0;
	}

	.plot {
		position: relative;
		height: 220px;
		margin-left: 48px;
	}

	svg {
		width: 100%;
		height: 100%;
		display: block;
		overflow: visible;
	}

	.guide {
		stroke: var(--border);
		stroke-dasharray: 3 5;
		vector-effect: non-scaling-stroke;
	}

	.base {
		stroke: var(--border-strong);
		vector-effect: non-scaling-stroke;
	}

	.bar {
		fill: var(--brand);
		transition: opacity var(--fast) var(--ease);
	}

	.bar.dim {
		opacity: 0.45;
	}

	.bar.on {
		fill: var(--brand-strong);
	}

	.scale span {
		position: absolute;
		left: -48px;
		width: 40px;
		text-align: right;
		transform: translateY(-50%);
		font-size: 0.75rem;
		color: var(--faint);
	}

	.ticks {
		position: relative;
		height: 22px;
		margin: 8px 0 0 48px;
	}

	.ticks span {
		position: absolute;
		transform: translateX(-50%);
		font-size: 0.75rem;
		color: var(--faint);
		white-space: nowrap;
	}

	.tip {
		position: absolute;
		transform: translate(-50%, calc(-100% - 10px));
		display: grid;
		gap: 1px;
		padding: 6px 10px;
		border-radius: 8px;
		background: var(--text);
		color: var(--bg);
		font-size: 0.75rem;
		line-height: 1.3;
		white-space: nowrap;
		pointer-events: none;
		box-shadow: 0 6px 18px -6px var(--shade);
	}

	.tip b {
		font-size: 0.875rem;
		font-weight: 640;
	}

	.tip span {
		opacity: 0.7;
	}
</style>
