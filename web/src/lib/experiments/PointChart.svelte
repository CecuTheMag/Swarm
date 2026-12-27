<script lang="ts">
	// One series of points joined by a line (spec 0063): a result against a setting, or the
	// course of one run. The numbers are in the table beside it.
	let {
		points,
		x: xName,
		y: yName,
		label,
		dots = false,
		testid
	}: {
		points: [number, number][];
		/** What the axes measure. */
		x: string;
		y: string;
		/** What the drawing is, for who does not see it. */
		label: string;
		/** Marks every point: for results, of which there are few. */
		dots?: boolean;
		testid?: string;
	} = $props();

	const sorted = $derived([...points].sort((a, b) => a[0] - b[0]));
	/** Several results at one place are a cloud: a line through them would say nothing. */
	const joined = $derived(sorted.every((p, i) => i === 0 || p[0] !== sorted[i - 1][0]));

	// Drawn at the width it is shown at, so text and lines keep their pixel sizes.
	let width = $state(560);
	const W = $derived(Math.max(260, Math.round(width)));
	const H = 280;
	const PAD = { left: 58, right: 16, top: 14, bottom: 30 };

	/** Round steps that cover `from`..`to`, about `count` of them. */
	function ticks(from: number, to: number, count: number): number[] {
		if (from === to) {
			const room = Math.abs(from) / 10 || 1;
			return ticks(from - room, to + room, count);
		}
		const raw = (to - from) / count;
		const power = 10 ** Math.floor(Math.log10(raw));
		const step = [1, 2, 5, 10].map((m) => m * power).find((s) => s >= raw * 0.999)!;
		const first = Math.floor(from / step + 1e-9);
		const last = Math.ceil(to / step - 1e-9);
		return Array.from({ length: last - first + 1 }, (_, i) =>
			Number(((first + i) * step).toPrecision(10))
		);
	}
	const span = (axis: 0 | 1) => {
		const values = sorted.map((p) => p[axis]);
		return [Math.min(...values), Math.max(...values)] as const;
	};
	const xs = $derived(ticks(...span(0), W < 420 ? 4 : 8));
	const ys = $derived(ticks(...span(1), 5));
	const x = (v: number) =>
		PAD.left + ((v - xs[0]) / (xs[xs.length - 1] - xs[0])) * (W - PAD.left - PAD.right);
	const y = (v: number) =>
		PAD.top + (1 - (v - ys[0]) / (ys[ys.length - 1] - ys[0])) * (H - PAD.top - PAD.bottom);
	const path = $derived(
		sorted
			.map((p, i) => `${i === 0 ? 'M' : 'L'}${x(p[0]).toFixed(1)},${y(p[1]).toFixed(1)}`)
			.join('')
	);
	const number = (v: number) => v.toLocaleString('bg-BG', { maximumSignificantDigits: 5 });

	let hover = $state<number | null>(null);
	function move(event: PointerEvent) {
		const box = (event.currentTarget as SVGSVGElement).getBoundingClientRect();
		const at = ((event.clientX - box.left) / box.width) * W;
		let best = 0;
		sorted.forEach((p, i) => {
			if (Math.abs(x(p[0]) - at) < Math.abs(x(sorted[best][0]) - at)) best = i;
		});
		hover = best;
	}
	const near = $derived(hover === null ? undefined : sorted[hover]);
</script>

{#if sorted.length > 0}
	<figure data-testid={testid}>
		<figcaption class="muted small">↑ {yName}</figcaption>
		<div class="plot" bind:clientWidth={width}>
			<svg
				viewBox="0 0 {W} {H}"
				role="img"
				aria-label={label}
				onpointermove={move}
				onpointerleave={() => (hover = null)}
			>
				{#each ys as t (t)}
					<line class="grid" x1={PAD.left} x2={W - PAD.right} y1={y(t)} y2={y(t)} />
					<text class="tick" x={PAD.left - 8} y={y(t) + 4} text-anchor="end">{number(t)}</text>
				{/each}
				{#each xs as t (t)}
					<text class="tick" x={x(t)} y={H - 10} text-anchor="middle">{number(t)}</text>
				{/each}
				{#if near}
					<line class="cross" x1={x(near[0])} x2={x(near[0])} y1={PAD.top} y2={H - PAD.bottom} />
				{/if}
				{#if joined}<path class="line" d={path} />{/if}
				{#if dots || !joined}
					{#each sorted as p, i (i)}<circle class="dot" cx={x(p[0])} cy={y(p[1])} r="3.5" />{/each}
				{/if}
				{#if near}<circle class="dot" cx={x(near[0])} cy={y(near[1])} r="5.5" />{/if}
			</svg>
			{#if near}
				<div class="tip" style:left="{Math.min(78, Math.max(22, (x(near[0]) / W) * 100))}%">
					<span>{xName}: <strong>{number(near[0])}</strong></span>
					<span>{yName}: <strong>{number(near[1])}</strong></span>
				</div>
			{/if}
		</div>
		<p class="muted small across">{xName} →</p>
	</figure>
{/if}

<style>
	figure {
		--c: light-dark(#2a78d6, #3987e5);
		margin: 0;
	}
	.small {
		font-size: var(--text-sm);
	}
	.plot {
		position: relative;
	}
	svg {
		display: block;
		width: 100%;
		height: auto;
		touch-action: pan-y;
	}
	.grid {
		stroke: var(--border);
		stroke-width: 1;
	}
	.cross {
		stroke: var(--border-strong);
		stroke-width: 1;
	}
	.tick {
		fill: var(--muted);
		font-size: 11px;
		font-variant-numeric: tabular-nums;
	}
	.line {
		fill: none;
		stroke: var(--c);
		stroke-width: 2;
		stroke-linejoin: round;
	}
	.dot {
		fill: var(--c);
	}
	.across {
		margin: 0;
		text-align: right;
	}
	.tip {
		position: absolute;
		top: 8px;
		transform: translateX(-50%);
		display: grid;
		gap: 2px;
		padding: var(--s-2) var(--s-3);
		border: 1px solid var(--border-strong);
		border-radius: var(--radius);
		background: var(--surface);
		font-size: var(--text-xs);
		pointer-events: none;
	}
</style>
