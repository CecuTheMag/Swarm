<script lang="ts">
	import { onMount } from 'svelte';
	import { secrets } from './secrets.svelte.ts';

	// Bees for the secrets: a swarm that circles the pointer, a single fly-by, a burst from
	// a point. One full-screen canvas above everything, clicks pass through; it draws only
	// while bees are in the air and does nothing with reduced motion.

	let canvas: HTMLCanvasElement;

	interface Bee {
		x: number;
		y: number;
		vx: number;
		vy: number;
		/** Its own place in the circle around the target. */
		orbit: number;
		radius: number;
		size: number;
		phase: number;
		/** For the fly-by: a path instead of steering. */
		path?: (t: number) => { x: number; y: number };
		trail: { x: number; y: number }[];
	}

	let bees: Bee[] = [];
	let mode: 'swarm' | 'flyby' | 'burst' | null = null;
	let started = 0;
	let frame = 0;
	let px = -1;
	let py = -1;
	let w = 0;
	let h = 0;
	let dpr = 1;

	function size() {
		dpr = Math.min(2, devicePixelRatio || 1);
		w = innerWidth;
		h = innerHeight;
		canvas.width = Math.round(w * dpr);
		canvas.height = Math.round(h * dpr);
	}

	function edge(): { x: number; y: number } {
		const side = Math.floor(Math.random() * 4);
		const r = Math.random();
		return side === 0
			? { x: -30, y: r * h }
			: side === 1
				? { x: w + 30, y: r * h }
				: side === 2
					? { x: r * w, y: -30 }
					: { x: r * w, y: h + 30 };
	}

	function bee(x: number, y: number, extra: Partial<Bee> = {}): Bee {
		return {
			x,
			y,
			vx: 0,
			vy: 0,
			orbit: Math.random() * Math.PI * 2,
			radius: 40 + Math.random() * 120,
			size: 0.8 + Math.random() * 0.5,
			phase: Math.random() * 10,
			trail: [],
			...extra
		};
	}

	function play(kind: 'swarm' | 'flyby' | 'burst', x?: number, y?: number) {
		if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
		size();
		mode = kind;
		started = performance.now();
		if (kind === 'swarm') {
			bees = Array.from({ length: 36 }, () => {
				const p = edge();
				return bee(p.x, p.y);
			});
		} else if (kind === 'flyby') {
			const fromLeft = Math.random() < 0.5;
			const y0 = h * (0.25 + Math.random() * 0.4);
			bees = [
				bee(0, y0, {
					size: 1.6,
					path: (t) => {
						const k = t / 3400;
						const x = fromLeft ? -40 + (w + 80) * k : w + 40 - (w + 80) * k;
						// A loop in the middle of the flight.
						const loop = Math.exp(-(((k - 0.5) / 0.09) ** 2));
						return {
							x: x + (fromLeft ? 1 : -1) * Math.sin(k * 40) * 60 * loop,
							y: y0 + Math.sin(k * 9) * 38 - Math.cos(k * 40) * 60 * loop
						};
					}
				})
			];
		} else {
			const cx = x ?? w / 2;
			const cy = y ?? h / 2;
			bees = Array.from({ length: 14 }, (_, i) => {
				const a = (i / 14) * Math.PI * 2 + Math.random() * 0.3;
				const sp = 5 + Math.random() * 4;
				return bee(cx, cy, { vx: Math.cos(a) * sp, vy: Math.sin(a) * sp });
			});
		}
		if (!frame) frame = requestAnimationFrame(loop);
	}

	function drawBee(ctx: CanvasRenderingContext2D, b: Bee, t: number) {
		const angle = Math.atan2(b.vy, b.vx);
		const s = 7 * b.size;
		// Trail: a fading line of dots where it has been.
		ctx.fillStyle = 'rgb(255 178 46 / 0.35)';
		for (let i = 0; i < b.trail.length; i += 2) {
			const p = b.trail[i];
			ctx.globalAlpha = (i / b.trail.length) * 0.6;
			ctx.beginPath();
			ctx.arc(p.x, p.y, 1.1, 0, Math.PI * 2);
			ctx.fill();
		}
		ctx.globalAlpha = 1;
		ctx.save();
		ctx.translate(b.x, b.y + Math.sin(t / 90 + b.phase) * 1.2);
		ctx.rotate(angle);
		// Wings, beating.
		const flap = Math.abs(Math.sin(t / 22 + b.phase));
		ctx.fillStyle = 'rgb(255 255 255 / 0.55)';
		ctx.strokeStyle = 'rgb(255 255 255 / 0.8)';
		ctx.lineWidth = 0.6;
		for (const side of [-1, 1]) {
			ctx.beginPath();
			ctx.ellipse(
				-s * 0.1,
				side * s * 0.55,
				s * 0.62,
				s * (0.22 + flap * 0.3),
				side * 0.5,
				0,
				Math.PI * 2
			);
			ctx.fill();
			ctx.stroke();
		}
		// Body: honey with dark bands, a dark head.
		ctx.fillStyle = '#ffb22e';
		ctx.beginPath();
		ctx.ellipse(0, 0, s, s * 0.6, 0, 0, Math.PI * 2);
		ctx.fill();
		ctx.save();
		ctx.clip();
		ctx.fillStyle = '#1a1002';
		for (const bx of [-0.5, 0, 0.5]) ctx.fillRect(bx * s - s * 0.12, -s, s * 0.24, s * 2);
		ctx.restore();
		ctx.fillStyle = '#1a1002';
		ctx.beginPath();
		ctx.arc(s * 0.95, 0, s * 0.38, 0, Math.PI * 2);
		ctx.fill();
		// Sting.
		ctx.beginPath();
		ctx.moveTo(-s * 1.0, -s * 0.12);
		ctx.lineTo(-s * 1.35, 0);
		ctx.lineTo(-s * 1.0, s * 0.12);
		ctx.fill();
		ctx.restore();
	}

	function loop(t: number) {
		frame = 0;
		const ctx = canvas.getContext('2d');
		if (!ctx || !mode) return;
		const age = t - started;
		ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
		ctx.clearRect(0, 0, w, h);
		const leaving = mode === 'swarm' ? age > 11000 : mode === 'burst' ? age > 1400 : false;
		for (const b of bees) {
			if (b.path) {
				const p = b.path(age);
				b.vx = p.x - b.x;
				b.vy = p.y - b.y;
				b.x = p.x;
				b.y = p.y;
			} else {
				let tx: number;
				let ty: number;
				if (leaving) {
					// Away from the centre, off the screen.
					tx = b.x + (b.x - w / 2) * 2;
					ty = b.y + (b.y - h / 2) * 2 - 200;
				} else if (mode === 'swarm') {
					const cx = px >= 0 ? px : w / 2;
					const cy = py >= 0 ? py : h / 2;
					b.orbit += 0.03 + 0.012 / b.size;
					tx = cx + Math.cos(b.orbit) * b.radius;
					ty = cy + Math.sin(b.orbit * 1.3) * b.radius * 0.6;
				} else {
					tx = b.x + b.vx * 4;
					ty = b.y + b.vy * 4 - 1.5;
				}
				const k = mode === 'burst' && !leaving ? 0.002 : 0.012;
				b.vx = (b.vx + (tx - b.x) * k + (Math.random() - 0.5) * 0.9) * 0.94;
				b.vy = (b.vy + (ty - b.y) * k + (Math.random() - 0.5) * 0.9) * 0.94;
				const speed = Math.hypot(b.vx, b.vy);
				const max = leaving ? 14 : 9;
				if (speed > max) {
					b.vx = (b.vx / speed) * max;
					b.vy = (b.vy / speed) * max;
				}
				b.x += b.vx;
				b.y += b.vy;
			}
			b.trail.push({ x: b.x, y: b.y });
			if (b.trail.length > 18) b.trail.shift();
			drawBee(ctx, b, t);
		}
		const gone =
			(mode === 'flyby' && age > 3500) ||
			(leaving && bees.every((b) => b.x < -60 || b.x > w + 60 || b.y < -60 || b.y > h + 60)) ||
			age > 16000;
		if (gone) {
			mode = null;
			bees = [];
			ctx.clearRect(0, 0, w, h);
			return;
		}
		frame = requestAnimationFrame(loop);
	}

	$effect(() => {
		const s = secrets.show;
		if (s) play(s.kind, s.x, s.y);
	});

	onMount(() => {
		const move = (e: PointerEvent) => {
			px = e.clientX;
			py = e.clientY;
		};
		addEventListener('pointermove', move, { passive: true });
		addEventListener('resize', size);
		size();
		return () => {
			cancelAnimationFrame(frame);
			removeEventListener('pointermove', move);
			removeEventListener('resize', size);
		};
	});
</script>

<canvas bind:this={canvas} class="bees" aria-hidden="true"></canvas>

<style>
	.bees {
		position: fixed;
		inset: 0;
		width: 100vw;
		height: 100vh;
		z-index: 95;
		pointer-events: none;
	}
</style>
