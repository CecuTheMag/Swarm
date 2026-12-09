<script lang="ts">
	import { onMount } from 'svelte';
	import { HiveModel, layout, type Kind, type Layout } from './hive-field.ts';
	import { resolveColor, withAlpha } from './theme.svelte.ts';
	import type { WorkerSummary } from '#lib/protocol/WorkerSummary.ts';

	// The home page's live honeycomb: the real network, one cell per device (see
	// hive-field.ts for what each state means). The middle cell is the coordinator — the
	// queen — and every result a device returns flies to it as a spark. The pointer lights
	// the cell under it (naming the device's kind and work); a click sends a wave through
	// the comb. One canvas, drawn only while something changes, at most 30 frames a second,
	// and not at all while the tab is hidden or the field is off screen. Decorative: the
	// numbers beside it carry the same facts.

	let { workers, caught }: { workers: WorkerSummary[]; caught: ReadonlySet<string> } = $props();

	let canvas: HTMLCanvasElement;
	let host: HTMLDivElement;
	/** Average milliseconds per drawn frame, for checking the budget (data-frame-ms,
	 * written at most once a second so measuring does not itself touch the DOM). */
	let frameMs = 0;
	let reported = 0;

	const model = new HiveModel();
	let field: Layout = { r: 0, slots: [] };
	/** The queen's place: the field's focal point (slot 0 of the layout, kept free). */
	let queen = { x: 0, y: 0 };
	let width = 0;
	let height = 0;
	let dpr = 1;

	interface Palette {
		empty: string;
		emptyLine: string;
		kind: Record<Kind, string>;
		line: Record<Kind, string>;
		/** A returned result: the cell lights in amber, never towards the background. */
		flash: string;
		flashLine: string;
		bad: string;
		brand: string;
		hi: string;
		glow: string;
	}
	let palette: Palette | null = null;
	/** The empty honeycomb, drawn once per size and theme, copied under every frame. */
	let base: HTMLCanvasElement | null = null;

	// ---- Life on top of the model: sparks to the queen, waves, the hovered cell. ----
	interface Spark {
		x: number;
		y: number;
		t0: number;
	}
	let sparks: Spark[] = [];
	let waves: { x: number; y: number; t0: number }[] = [];
	let hover = -1;
	let label = $state<{ x: number; y: number; text: string } | null>(null);
	/** When each device last returned work, as last seen: a change is a new spark. */
	// eslint-disable-next-line svelte/prefer-svelte-reactivity -- bookkeeping for sparks; nothing renders from it
	const seen = new Map<string, number | null>();
	const SPARK_MS = 720;
	const WAVE_MS = 1400;

	function readPalette(): Palette {
		const c = (css: string) => resolveColor(host, css);
		const brand = c('var(--brand)');
		const muted = c('var(--muted)');
		return {
			empty: c('var(--fill)'),
			emptyLine: c('var(--border-strong)'),
			// Told apart by amber weight, not by more hues: solid, light, neutral.
			kind: {
				gpu: brand,
				cpu: withAlpha(brand, 0.38),
				server: withAlpha(muted, 0.34)
			},
			line: {
				gpu: brand,
				cpu: brand,
				server: withAlpha(muted, 0.7)
			},
			flash: withAlpha(brand, 0.42),
			flashLine: c('var(--brand-ink)'),
			bad: c('var(--bad)'),
			brand,
			hi: c('var(--brand-strong)'),
			glow: withAlpha(brand, 0.55)
		};
	}

	function hexPath(ctx: CanvasRenderingContext2D, x: number, y: number, r: number) {
		ctx.beginPath();
		for (let k = 0; k < 6; k++) {
			const a = (Math.PI / 3) * k + Math.PI / 6;
			const px = x + r * Math.cos(a);
			const py = y + r * Math.sin(a);
			if (k === 0) ctx.moveTo(px, py);
			else ctx.lineTo(px, py);
		}
		ctx.closePath();
	}

	/** The device slots: every slot of the layout but the queen's. */
	const slotAt = (i: number) => field.slots[i + 1];

	function relayout() {
		const rect = host.getBoundingClientRect();
		width = rect.width;
		height = rect.height;
		if (width === 0 || height === 0) return;
		dpr = Math.min(2, window.devicePixelRatio || 1);
		canvas.width = Math.round(width * dpr);
		canvas.height = Math.round(height * dpr);
		// Cells about 1/16 of the field's width; smaller only when the network outgrows it.
		const r = Math.max(12, Math.min(26, width / 16));
		// Centred a little high: the figures card covers the bottom of the field.
		field = layout(width, height, Math.max(model.size, workers.length) + 1, r, {
			x: width / 2,
			y: height * 0.4
		});
		queen = field.slots[0] ?? { x: width / 2, y: height * 0.4 };
		model.setCapacity(Math.max(0, field.slots.length - 1));
		palette = readPalette();
		base = document.createElement('canvas');
		base.width = canvas.width;
		base.height = canvas.height;
		const ctx = base.getContext('2d')!;
		ctx.scale(dpr, dpr);
		ctx.lineWidth = 1;
		// Cells further from the queen are fainter: the comb fades into the dark.
		const reach = Math.hypot(width, height) * 0.55;
		for (const { x, y } of field.slots.slice(1)) {
			const fade = Math.max(0.25, 1 - Math.hypot(x - queen.x, y - queen.y) / reach);
			ctx.globalAlpha = fade;
			hexPath(ctx, x, y, field.r * 0.9);
			ctx.fillStyle = palette.empty;
			ctx.fill();
			ctx.strokeStyle = palette.emptyLine;
			ctx.stroke();
		}
		ctx.globalAlpha = 1;
		draw(Date.now());
	}

	function drawQueen(ctx: CanvasRenderingContext2D, now: number) {
		if (!palette) return;
		const r = field.r * 0.9;
		// A slow breath, and a brighter one for each spark that has just arrived.
		const arrived = sparks.some((s) => now - s.t0 > SPARK_MS * 0.85 && now - s.t0 < SPARK_MS + 300);
		const breath = 0.5 + 0.5 * Math.sin(now / 900);
		ctx.save();
		ctx.shadowColor = palette.glow;
		ctx.shadowBlur = arrived ? 26 : 10 + 6 * breath;
		hexPath(ctx, queen.x, queen.y, r * 1.02);
		const g = ctx.createLinearGradient(queen.x, queen.y - r, queen.x, queen.y + r);
		g.addColorStop(0, palette.hi);
		g.addColorStop(1, palette.brand);
		ctx.fillStyle = g;
		ctx.globalAlpha = 0.18 + (arrived ? 0.25 : 0.06 * breath);
		ctx.fill();
		ctx.globalAlpha = 1;
		ctx.lineWidth = 1.5;
		ctx.strokeStyle = palette.brand;
		ctx.stroke();
		ctx.restore();
		// The crown: three small cells, like the mark.
		ctx.fillStyle = palette.brand;
		const s = r * 0.2;
		for (const [dx, dy] of [
			[0, -s * 1.2],
			[-s * 1.05, s * 0.6],
			[s * 1.05, s * 0.6]
		]) {
			hexPath(ctx, queen.x + dx, queen.y + dy, s);
			ctx.fill();
		}
	}

	/** Draws the field at `now`; returns whether it is still changing. */
	function draw(now: number): boolean {
		const ctx = canvas.getContext('2d');
		if (!ctx || !base || !palette) return false;
		const started = performance.now();
		ctx.setTransform(1, 0, 0, 1, 0, 0);
		ctx.clearRect(0, 0, canvas.width, canvas.height);
		ctx.drawImage(base, 0, 0);
		ctx.scale(dpr, dpr);
		ctx.lineWidth = 1;

		// Waves: rings of lit hairlines spreading from a click.
		waves = waves.filter((w) => now - w.t0 < WAVE_MS);
		if (waves.length) {
			ctx.strokeStyle = palette.brand;
			for (const w of waves) {
				const front = ((now - w.t0) / WAVE_MS) * Math.max(width, height);
				const fade = 1 - (now - w.t0) / WAVE_MS;
				for (const at of field.slots.slice(1)) {
					const d = Math.abs(Math.hypot(at.x - w.x, at.y - w.y) - front);
					if (d > field.r * 2.2) continue;
					ctx.globalAlpha = (1 - d / (field.r * 2.2)) * fade * 0.8;
					hexPath(ctx, at.x, at.y, field.r * 0.9);
					ctx.stroke();
				}
			}
			ctx.globalAlpha = 1;
		}

		for (const cell of model.frame(now)) {
			const at = slotAt(cell.slot);
			if (!at || cell.alpha <= 0) continue;
			const r = field.r * 0.9 * cell.scale;
			hexPath(ctx, at.x, at.y, r);
			// Idle devices stay clearly above the empty cells, at half strength.
			ctx.globalAlpha = cell.alpha * (0.5 + 0.5 * cell.activity);
			ctx.fillStyle = cell.caught ? palette.bad : palette.kind[cell.kind];
			ctx.fill();
			if (!cell.caught && cell.kind !== 'gpu') {
				ctx.strokeStyle = palette.line[cell.kind];
				ctx.stroke();
			}
			if (cell.flash > 0 && !cell.caught) {
				ctx.save();
				ctx.globalAlpha = cell.alpha * cell.flash;
				ctx.shadowColor = palette.glow;
				ctx.shadowBlur = 18 * cell.flash;
				if (cell.kind !== 'gpu') {
					ctx.fillStyle = palette.flash;
					ctx.fill();
				}
				ctx.lineWidth = 1.5;
				ctx.strokeStyle = palette.flashLine;
				ctx.stroke();
				ctx.restore();
			}
		}
		ctx.globalAlpha = 1;

		drawQueen(ctx, now);

		// Sparks: each result on its way to the queen, a bright head and a fading tail.
		sparks = sparks.filter((s) => now - s.t0 < SPARK_MS + 300);
		for (const s of sparks) {
			const k = Math.min(1, (now - s.t0) / SPARK_MS);
			if (k >= 1) continue;
			const e = k * k * (3 - 2 * k);
			// A slight arc, so the paths do not all look ruled.
			const mx = (s.x + queen.x) / 2 + (queen.y - s.y) * 0.18;
			const my = (s.y + queen.y) / 2 - (queen.x - s.x) * 0.18;
			const pt = (t: number) => ({
				x: (1 - t) * (1 - t) * s.x + 2 * (1 - t) * t * mx + t * t * queen.x,
				y: (1 - t) * (1 - t) * s.y + 2 * (1 - t) * t * my + t * t * queen.y
			});
			ctx.lineCap = 'round';
			for (let i = 0; i < 6; i++) {
				const t0 = Math.max(0, e - 0.04 * (i + 1));
				const a = pt(t0);
				const b = pt(Math.max(0, e - 0.04 * i));
				ctx.globalAlpha = (1 - i / 6) * 0.9;
				ctx.strokeStyle = palette.hi;
				ctx.lineWidth = 2.4 - i * 0.3;
				ctx.beginPath();
				ctx.moveTo(a.x, a.y);
				ctx.lineTo(b.x, b.y);
				ctx.stroke();
			}
			const head = pt(e);
			ctx.globalAlpha = 1;
			ctx.save();
			ctx.shadowColor = palette.glow;
			ctx.shadowBlur = 12;
			ctx.fillStyle = palette.hi;
			ctx.beginPath();
			ctx.arc(head.x, head.y, 2.6, 0, Math.PI * 2);
			ctx.fill();
			ctx.restore();
		}
		ctx.globalAlpha = 1;
		ctx.lineCap = 'butt';

		// The hovered cell: a honey outline.
		if (hover >= 0) {
			const at = field.slots[hover];
			if (at) {
				ctx.lineWidth = 1.6;
				ctx.strokeStyle = palette.brand;
				hexPath(ctx, at.x, at.y, field.r * 0.9);
				ctx.stroke();
				ctx.lineWidth = 1;
			}
		}

		const cost = performance.now() - started;
		frameMs = frameMs === 0 ? cost : frameMs * 0.9 + cost * 0.1;
		if (reported === 0 || started - reported > 1000) {
			reported = started;
			host.dataset.frameMs = frameMs.toFixed(2);
		}
		return model.animating(now) || sparks.length > 0 || waves.length > 0;
	}

	let running = false;
	let visible = true;
	let onScreen = true;
	let lastFrame = 0;
	let wake: ReturnType<typeof setTimeout> | undefined;

	function schedule() {
		if (running || !visible || !onScreen) return;
		running = true;
		requestAnimationFrame(loop);
	}

	function loop(t: number) {
		if (!visible || !onScreen) {
			running = false;
			return;
		}
		// 30 frames a second at most; 15 if a frame ever costs more than a few ms.
		const interval = frameMs > 4 ? 66 : 33;
		if (t - lastFrame < interval) {
			requestAnimationFrame(loop);
			return;
		}
		lastFrame = t;
		const now = Date.now();
		model.prune(now);
		if (draw(now)) {
			requestAnimationFrame(loop);
			return;
		}
		running = false;
		// Asleep until the next event, or until a device goes idle.
		clearTimeout(wake);
		const next = model.nextChange(now);
		if (next !== null) wake = setTimeout(schedule, next - now + 16);
	}

	/** New results since last time: a spark from each of those cells. */
	function spawnSparks(now: number) {
		for (const cell of model.cells.values()) {
			const before = seen.get(cell.id);
			if (
				before !== undefined &&
				cell.workedAt !== null &&
				cell.workedAt !== before &&
				!model.reduced
			) {
				const at = slotAt(cell.slot);
				if (at && sparks.length < 60) sparks.push({ x: at.x, y: at.y, t0: now });
			}
			seen.set(cell.id, cell.workedAt);
		}
	}

	// Every state change from the stream.
	$effect(() => {
		const now = Date.now();
		const changed = model.update(workers, caught, now);
		if (!canvas) return;
		if (model.size > field.slots.length - 1) relayout();
		spawnSparks(now);
		if (changed) {
			if (model.reduced) draw(now);
			schedule();
		}
	});

	/** The slot under a point, or -1. */
	function slotUnder(x: number, y: number): number {
		let best = -1;
		let bestD = field.r * 0.9;
		field.slots.forEach((s, i) => {
			const d = Math.hypot(s.x - x, s.y - y);
			if (d < bestD) {
				bestD = d;
				best = i;
			}
		});
		return best;
	}

	const kindText: Record<Kind, string> = {
		gpu: 'Видеокарта',
		cpu: 'Процесор',
		server: 'Сървър'
	};

	function onMove(e: PointerEvent) {
		if (e.pointerType !== 'mouse') return;
		const r = host.getBoundingClientRect();
		const x = e.clientX - r.left;
		const y = e.clientY - r.top;
		const slot = slotUnder(x, y);
		if (slot === hover) return;
		hover = slot;
		if (slot === 0) {
			label = { x: queen.x, y: queen.y, text: 'Координатор · раздава и проверява' };
		} else {
			const cell = [...model.cells.values()].find((c) => c.slot === slot - 1 && c.leftAt === null);
			label = cell
				? {
						x: field.slots[slot].x,
						y: field.slots[slot].y,
						text: cell.caught
							? 'Хванат измамник · блокиран'
							: `${kindText[cell.kind]} · ${cell.unitsDone} ${cell.unitsDone === 1 ? 'част' : 'части'}`
					}
				: null;
		}
		draw(Date.now());
	}

	function onLeave() {
		hover = -1;
		label = null;
		draw(Date.now());
	}

	function onDown(e: PointerEvent) {
		if (model.reduced) return;
		const r = host.getBoundingClientRect();
		waves = [...waves.slice(-2), { x: e.clientX - r.left, y: e.clientY - r.top, t0: Date.now() }];
		schedule();
	}

	onMount(() => {
		const reduce = matchMedia('(prefers-reduced-motion: reduce)');
		model.reduced = reduce.matches;
		const onMotion = () => {
			model.reduced = reduce.matches;
			draw(Date.now());
		};
		const onTheme = () => relayout();
		reduce.addEventListener('change', onMotion);
		addEventListener('swarm:theme', onTheme);

		const onVisibility = () => {
			visible = document.visibilityState === 'visible';
			if (visible) {
				draw(Date.now());
				schedule();
			}
		};
		document.addEventListener('visibilitychange', onVisibility);
		visible = document.visibilityState === 'visible';

		const resize = new ResizeObserver(() => relayout());
		resize.observe(host);
		const view = new IntersectionObserver(([entry]) => {
			onScreen = entry.isIntersecting;
			if (onScreen) {
				draw(Date.now());
				schedule();
			}
		});
		view.observe(host);

		relayout();
		return () => {
			reduce.removeEventListener('change', onMotion);
			removeEventListener('swarm:theme', onTheme);
			document.removeEventListener('visibilitychange', onVisibility);
			resize.disconnect();
			view.disconnect();
			clearTimeout(wake);
			visible = false;
		};
	});
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="field"
	bind:this={host}
	data-testid="live-hive"
	onpointermove={onMove}
	onpointerleave={onLeave}
	onpointerdown={onDown}
>
	<canvas bind:this={canvas} aria-hidden="true"></canvas>
	<div class="shimmer" aria-hidden="true"></div>
	{#if label}
		<span class="tip mono" style:left="{label.x}px" style:top="{label.y}px" aria-hidden="true">
			{label.text}
		</span>
	{/if}
</div>

<style>
	.field {
		position: absolute;
		inset: 0;
		cursor: crosshair;
		touch-action: pan-y;
	}
	canvas {
		display: block;
		width: 100%;
		height: 100%;
	}
	/* A slow band of light crossing the comb now and then, so it never looks switched off.
	   Composited: no canvas frames for it. */
	.shimmer {
		position: absolute;
		inset: 0;
		pointer-events: none;
		background: linear-gradient(
			105deg,
			transparent 35%,
			color-mix(in srgb, var(--brand) 16%, transparent) 50%,
			transparent 65%
		);
		mix-blend-mode: plus-lighter;
		transform: translateX(-100%);
		animation: sweep 7s var(--ease-in-out) 1.2s infinite;
	}
	@keyframes sweep {
		0% {
			transform: translateX(-100%);
		}
		55%,
		100% {
			transform: translateX(100%);
		}
	}
	.tip {
		position: absolute;
		translate: -50% calc(-100% - 22px);
		padding: 5px 10px;
		border-radius: 8px;
		background: var(--text);
		color: var(--bg);
		font-size: 0.6875rem;
		letter-spacing: 0.02em;
		white-space: nowrap;
		pointer-events: none;
		box-shadow: var(--shadow);
	}
	.tip::after {
		content: '';
		position: absolute;
		left: 50%;
		bottom: -4px;
		width: 8px;
		height: 8px;
		translate: -50% 0;
		rotate: 45deg;
		background: inherit;
	}
	@media (prefers-reduced-motion: reduce) {
		.shimmer {
			display: none;
		}
	}
</style>
