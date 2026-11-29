<script lang="ts">
	// The mark: three cells of a honeycomb, each a device. `spin` plays the queen's turn.
	let { size = 28, spin = false }: { size?: number; spin?: boolean } = $props();
	const id = $props.id();
</script>

<svg
	width={size}
	height={size}
	viewBox="0 0 64 64"
	aria-hidden="true"
	class="mark"
	class:spin
	style:--size="{size}px"
>
	<defs>
		<linearGradient id="{id}-h" x1="0" y1="0" x2="0.4" y2="1">
			<stop offset="0" style:stop-color="var(--brand-strong)" />
			<stop offset="0.55" style:stop-color="var(--brand)" />
			<stop offset="1" style:stop-color="var(--brand-deep)" />
		</linearGradient>
	</defs>
	<g class="cells" fill="url(#{id}-h)">
		<path d="M32 6l11 6.4v12.7L32 31.5l-11-6.4V12.4z" class="c1" />
		<path d="M18.7 30.5l11 6.4v12.7l-11 6.4-11-6.4V36.9z" class="c2" />
		<path d="M45.3 30.5l11 6.4v12.7l-11 6.4-11-6.4V36.9z" class="c3" />
	</g>
	<!-- A glint on the top cell. -->
	<path d="M27 13.6l5-2.9 5 2.9" class="glint" />
</svg>

<style>
	.mark {
		overflow: visible;
	}
	.mark path {
		transition: transform var(--slow) var(--spring);
		transform-origin: center;
		transform-box: fill-box;
	}
	.c2 {
		opacity: 0.82;
	}
	.c3 {
		opacity: 0.6;
	}
	.glint {
		fill: none;
		stroke: rgb(255 255 255 / 0.7);
		stroke-width: 1.6;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	/* Hover: the cells lift in turn, like a comb breathing. */
	:global(a:hover) > .mark .c1,
	:global(a:hover) > .mark .glint {
		transform: translateY(-2.5px);
	}
	:global(a:hover) > .mark .c2 {
		transform: translate(-1.5px, 1px);
		transition-delay: 40ms;
	}
	:global(a:hover) > .mark .c3 {
		transform: translate(1.5px, 1px);
		transition-delay: 80ms;
	}
	/* The keeper of the hive (all six secrets): the mark glows gold. */
	:global(.keeper) .mark .cells {
		filter: drop-shadow(0 0 6px var(--brand-glow));
		animation: shimmer 3.6s var(--ease-in-out) infinite;
	}
	@keyframes shimmer {
		50% {
			filter: drop-shadow(0 0 12px var(--brand)) brightness(1.15);
		}
	}
	.spin .cells {
		animation: queen 1.4s var(--spring);
		transform-origin: 32px 34px;
	}
	.spin .c1 {
		animation: fly-1 1.4s var(--ease);
	}
	.spin .c2 {
		animation: fly-2 1.4s var(--ease);
	}
	.spin .c3 {
		animation: fly-3 1.4s var(--ease);
	}
	@keyframes queen {
		to {
			transform: rotate(360deg);
		}
	}
	@keyframes fly-1 {
		40% {
			transform: translateY(-9px) scale(1.15);
		}
	}
	@keyframes fly-2 {
		40% {
			transform: translate(-8px, 6px) scale(1.15);
		}
	}
	@keyframes fly-3 {
		40% {
			transform: translate(8px, 6px) scale(1.15);
		}
	}
</style>
