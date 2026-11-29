<script lang="ts">
	import { theme } from './theme.svelte.ts';

	// Day hive / night hive: a sun that sets into a crescent, inside a hexagon.
	const label = $derived(theme.dark ? 'Светла тема' : 'Тъмна тема');
</script>

<button
	class="switch"
	class:dark={theme.dark}
	onclick={() => theme.toggle()}
	aria-label={label}
	title={label}
	data-testid="theme-switch"
>
	<svg viewBox="0 0 24 24" aria-hidden="true">
		<mask id="theme-moon">
			<rect width="24" height="24" fill="#fff" />
			<circle class="bite" cx="24" cy="4" r="7" fill="#000" />
		</mask>
		<circle class="core" cx="12" cy="12" r="5" mask="url(#theme-moon)" />
		<g class="rays">
			<path
				d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"
			/>
		</g>
	</svg>
</button>

<style>
	.switch {
		width: 40px;
		height: 40px;
		min-height: 40px;
		padding: 0;
		border-radius: 50%;
		background: transparent;
		color: var(--text);
		box-shadow: none;
		flex: none;
	}
	.switch::after {
		display: none;
	}
	@media (hover: hover) {
		.switch:hover {
			background: var(--fill-strong);
			box-shadow: none;
		}
	}
	svg {
		width: 20px;
		height: 20px;
		overflow: visible;
		transition: transform 700ms var(--spring);
	}
	.dark svg {
		transform: rotate(-40deg);
	}
	.core {
		fill: currentColor;
		transform-origin: center;
		transform-box: fill-box;
		transition: transform 600ms var(--spring);
	}
	.dark .core {
		transform: scale(1.55);
	}
	.bite {
		transition:
			cx 600ms var(--ease),
			cy 600ms var(--ease);
	}
	.dark .bite {
		cx: 16.5px;
		cy: 8.5px;
	}
	.rays {
		stroke: currentColor;
		stroke-width: 1.8;
		stroke-linecap: round;
		fill: none;
		transform-origin: 12px 12px;
		transition:
			transform 600ms var(--spring),
			opacity 300ms var(--ease);
	}
	.dark .rays {
		transform: scale(0.4) rotate(90deg);
		opacity: 0;
	}
	@media (max-width: 760px) {
		.switch {
			width: 38px;
			height: 38px;
			min-height: 38px;
		}
	}
</style>
