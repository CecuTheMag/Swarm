<script lang="ts">
	import { onMount } from 'svelte';

	// The page's backdrop: warm light, a faint honeycomb, and a lantern under the pointer
	// that lights the comb around it. A click on empty page sends a wave of honey through
	// the comb; `swarm:pulse` events (a finished unit on the worker page) do the same from
	// where they happen. Pure CSS layers, moved by custom properties: no canvas, no frames
	// while nothing moves. Decorative throughout.

	let host: HTMLDivElement;
	let ripples = $state<{ id: number; x: number; y: number; strong: boolean }[]>([]);
	let next = 0;
	let lit = $state(false);
	let touch = $state(false);

	function ripple(x: number, y: number, strong = true) {
		if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
		const id = next++;
		ripples = [...ripples.slice(-3), { id, x, y, strong }];
		setTimeout(() => (ripples = ripples.filter((r) => r.id !== id)), 1700);
	}

	/** Not on links, buttons, fields, text, or anything else a click means something on. */
	function emptySpace(target: EventTarget | null) {
		if (!(target instanceof Element)) return false;
		if (
			target.closest(
				'a, button, input, select, textarea, label, summary, [role], canvas, svg, img, .card, .glass, p, h1, h2, h3, li, td, th, code, pre'
			)
		)
			return false;
		return true;
	}

	onMount(() => {
		const fine = matchMedia('(hover: hover) and (pointer: fine)');
		let frame = 0;
		let mx = innerWidth * 0.5;
		let my = innerHeight * 0.3;
		const flush = () => {
			frame = 0;
			host.style.setProperty('--mx', `${mx}px`);
			host.style.setProperty('--my', `${my}px`);
			host.style.setProperty('--sy', `${scrollY}`);
		};
		const queue = () => {
			if (!frame) frame = requestAnimationFrame(flush);
		};
		const move = (e: PointerEvent) => {
			if (e.pointerType !== 'mouse') return;
			mx = e.clientX;
			my = e.clientY;
			if (!lit) lit = true;
			queue();
		};
		const leave = () => (lit = false);
		const down = (e: PointerEvent) => {
			if (emptySpace(e.target)) ripple(e.clientX, e.clientY);
		};
		const pulse = (e: Event) => {
			const d = (e as CustomEvent<{ x: number; y: number; strong?: boolean }>).detail;
			if (d) ripple(d.x, d.y, d.strong ?? false);
		};
		addEventListener('pointermove', move, { passive: true });
		document.documentElement.addEventListener('pointerleave', leave);
		addEventListener('pointerdown', down, { passive: true });
		addEventListener('scroll', queue, { passive: true });
		addEventListener('swarm:pulse', pulse);
		touch = !fine.matches;
		flush();
		return () => {
			cancelAnimationFrame(frame);
			removeEventListener('pointermove', move);
			document.documentElement.removeEventListener('pointerleave', leave);
			removeEventListener('pointerdown', down);
			removeEventListener('scroll', queue);
			removeEventListener('swarm:pulse', pulse);
		};
	});
</script>

<div class="backdrop ambient" class:lit class:touch bind:this={host} aria-hidden="true">
	<div class="comb"></div>
	<div class="lantern"></div>
	<div class="comb lit-comb"></div>
	{#each ripples as r (r.id)}
		<div class="wave" class:strong={r.strong} style:--x="{r.x}px" style:--y="{r.y}px"></div>
	{/each}
	<div class="grain"></div>
</div>

<style>
	@property --wave {
		syntax: '<length>';
		inherits: false;
		initial-value: 0px;
	}
	/* Registered, so the touch-screen drift interpolates instead of jumping. */
	@property --mx {
		syntax: '<length>';
		inherits: true;
		initial-value: 0px;
	}
	@property --my {
		syntax: '<length>';
		inherits: true;
		initial-value: 0px;
	}

	.backdrop {
		--tile: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='56' height='97' viewBox='0 0 56 97'%3E%3Cpath d='M28 1 L55 16.5 L55 48.5 L28 64 L1 48.5 L1 16.5 Z M28 64 L28 97' fill='none' stroke='%23000' stroke-width='1.1'/%3E%3C/svg%3E");
		--mx: 50vw;
		--my: 30vh;
		--sy: 0;
	}

	.comb,
	.lantern,
	.wave,
	.grain {
		position: absolute;
		inset: 0;
		pointer-events: none;
	}

	/* The comb itself: hairlines, fading towards the bottom of the screen. */
	.comb {
		background: var(--comb-line);
		-webkit-mask:
			var(--tile) 0 calc(var(--sy) * -0.18px) / 56px 97px repeat,
			radial-gradient(120% 80% at 50% 0%, #000 30%, transparent 85%);
		-webkit-mask-composite: source-in;
		mask:
			var(--tile) 0 calc(var(--sy) * -0.18px) / 56px 97px repeat,
			radial-gradient(120% 80% at 50% 0%, #000 30%, transparent 85%);
		mask-composite: intersect;
	}

	/* Warm light pooled under the pointer. */
	.lantern {
		background: radial-gradient(
			340px circle at var(--mx) var(--my),
			color-mix(in srgb, var(--brand) 10%, transparent),
			transparent 70%
		);
		opacity: 0;
		transition: opacity var(--slow) var(--ease);
	}

	/* The comb lit by it: the same hairlines in honey, only near the pointer. */
	.lit-comb {
		background: var(--comb-lit);
		-webkit-mask:
			var(--tile) 0 calc(var(--sy) * -0.18px) / 56px 97px repeat,
			radial-gradient(220px circle at var(--mx) var(--my), #000, transparent 75%);
		-webkit-mask-composite: source-in;
		mask:
			var(--tile) 0 calc(var(--sy) * -0.18px) / 56px 97px repeat,
			radial-gradient(220px circle at var(--mx) var(--my), #000, transparent 75%);
		mask-composite: intersect;
		opacity: 0;
		transition: opacity var(--slow) var(--ease);
	}

	.lit .lantern,
	.lit .lit-comb {
		opacity: 1;
	}

	/* Touch screens have no pointer: the lantern drifts slowly over the top of the page. */
	.touch .lantern,
	.touch .lit-comb {
		opacity: 0.7;
		animation: drift 26s var(--ease-in-out) infinite alternate;
	}

	@keyframes drift {
		0% {
			--mx: 15vw;
			--my: 12vh;
		}
		50% {
			--mx: 80vw;
			--my: 30vh;
		}
		100% {
			--mx: 40vw;
			--my: 6vh;
		}
	}

	/* A wave through the comb: a ring of lit cells, growing and fading. */
	.wave {
		background: var(--comb-lit);
		-webkit-mask:
			var(--tile) 0 calc(var(--sy) * -0.18px) / 56px 97px repeat,
			radial-gradient(
				circle at var(--x) var(--y),
				transparent calc(var(--wave) - 70px),
				#000 calc(var(--wave) - 20px),
				transparent var(--wave)
			);
		-webkit-mask-composite: source-in;
		mask:
			var(--tile) 0 calc(var(--sy) * -0.18px) / 56px 97px repeat,
			radial-gradient(
				circle at var(--x) var(--y),
				transparent calc(var(--wave) - 70px),
				#000 calc(var(--wave) - 20px),
				transparent var(--wave)
			);
		mask-composite: intersect;
		animation: wave 1.6s var(--ease) forwards;
		opacity: 0.55;
	}

	.wave.strong {
		opacity: 1;
		filter: drop-shadow(0 0 6px var(--brand-glow));
	}

	@keyframes wave {
		from {
			--wave: 0px;
		}
		to {
			--wave: 620px;
			opacity: 0;
		}
	}

	/* Film grain, so the dark reads as a material and not as a void. */
	.grain {
		opacity: 0.045;
		background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='160' height='160'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='0.9' numOctaves='2' stitchTiles='stitch'/%3E%3CfeColorMatrix values='0 0 0 0 0.5 0 0 0 0 0.4 0 0 0 0 0.2 0 0 0 1.4 -0.2'/%3E%3C/filter%3E%3Crect width='160' height='160' filter='url(%23n)'/%3E%3C/svg%3E");
	}

	@media (prefers-reduced-motion: reduce) {
		.touch .lantern,
		.touch .lit-comb {
			animation: none;
		}
	}
</style>
