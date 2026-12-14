<script lang="ts">
	// The computer as one cell of the comb. Honey fills it to the share of time it may
	// compute (the power); while it computes, the surface ripples and the cell glows.
	// Waiting, the honey sets; paused, the cell is empty. Nothing moves unless it computes.
	import type { Tone } from '../view';

	let { tone, power, size = 176 }: { tone: Tone; power: number; size?: number } = $props();
	const id = $props.id();

	// 25 % still shows honey; 100 % stops short of the top edge.
	const level = $derived(230 - (0.16 + (0.74 * Math.min(100, Math.max(0, power))) / 100) * 230);
	const full = $derived(tone === 'computing' || tone === 'ready');
	const empty = $derived(tone === 'paused' || tone === 'connecting');
	const hex = 'M100 4 L196 59.4 L196 171.6 L100 227 L4 171.6 L4 59.4 Z';
	// Two periods of a gentle wave, 400 wide, slid by one period while computing.
	const wave =
		'M0 0 C 33 -7, 67 -7, 100 0 S 167 7, 200 0 S 267 -7, 300 0 S 367 7, 400 0 V 260 H 0 Z';
</script>

<div
	class="cell"
	class:computing={tone === 'computing'}
	class:full
	class:empty
	style:--size="{size}px"
	role="img"
	aria-label={tone === 'computing' ? 'Изчислява' : tone === 'paused' ? 'На пауза' : 'Изчаква'}
>
	<svg viewBox="0 0 200 231" width={size} height={size * 1.155}>
		<defs>
			<clipPath id="{id}-clip"><path d={hex} /></clipPath>
			<linearGradient id="{id}-honey" x1="0" y1="0" x2="0.35" y2="1">
				<stop offset="0" style:stop-color="var(--brand-strong)" />
				<stop offset="0.5" style:stop-color="var(--brand)" />
				<stop offset="1" style:stop-color="var(--brand-deep)" />
			</linearGradient>
			<radialGradient id="{id}-sheen" cx="0.3" cy="0.15" r="0.9">
				<stop offset="0" stop-color="#fff" stop-opacity="0.38" />
				<stop offset="0.5" stop-color="#fff" stop-opacity="0" />
			</radialGradient>
		</defs>
		<path d={hex} class="well" />
		<g clip-path="url(#{id}-clip)">
			<g class="honey" style:transform="translateY({empty ? 236 : level}px)">
				<path d={wave} class="surface back" fill="url(#{id}-honey)" />
				<path d={wave} class="surface" fill="url(#{id}-honey)" />
			</g>
			<rect width="200" height="231" fill="url(#{id}-sheen)" class="sheen" />
		</g>
		<path d={hex} class="rim" />
	</svg>
</div>

<style>
	.cell {
		position: relative;
		width: var(--size);
		flex: none;
		display: grid;
		place-items: center;
	}

	/* The glow is a separate layer that only fades: no filter is redrawn per frame. */
	.cell::before {
		content: '';
		position: absolute;
		inset: 8% 4%;
		clip-path: var(--hex);
		background: radial-gradient(closest-side, var(--brand-glow), transparent);
		filter: blur(22px);
		opacity: 0;
		transform: scale(1.18);
		transition: opacity var(--slow) var(--ease);
	}

	.computing::before {
		opacity: 1;
		animation: breathe 3.2s var(--ease-in-out) infinite alternate;
	}

	svg {
		position: relative;
		overflow: visible;
		display: block;
	}

	.well {
		fill: var(--fill);
		transition: fill var(--base) var(--ease);
	}

	.rim {
		fill: none;
		stroke: var(--border-strong);
		stroke-width: 2.5;
		stroke-linejoin: round;
		transition: stroke var(--base) var(--ease);
	}

	.full .rim {
		stroke: color-mix(in srgb, var(--brand-deep) 55%, transparent);
	}

	.honey {
		transition:
			transform var(--slower) var(--ease),
			opacity var(--base) var(--ease);
		opacity: 0.42;
	}

	.full .honey {
		opacity: 1;
	}

	.surface {
		transform: translateX(-200px);
	}

	.surface.back {
		opacity: 0.45;
		transform: translate(-100px, -5px);
	}

	.computing .surface {
		animation: flow 4.8s linear infinite;
	}

	.computing .surface.back {
		animation: flow-back 7.2s linear infinite;
	}

	.sheen {
		opacity: 0.55;
		pointer-events: none;
	}

	.empty .sheen {
		opacity: 0.2;
	}

	@keyframes flow {
		from {
			transform: translateX(-200px);
		}
		to {
			transform: translateX(0);
		}
	}

	@keyframes flow-back {
		from {
			transform: translate(0, -5px);
		}
		to {
			transform: translate(-200px, -5px);
		}
	}

	@keyframes breathe {
		from {
			opacity: 0.55;
		}
		to {
			opacity: 1;
		}
	}
</style>
