<script lang="ts">
	import { resolve } from '$app/paths';
	import Icon from '#lib/ui/Icon.svelte';
	import { reveal } from '#lib/ui/reveal.ts';
	import { magnetic } from '#lib/ui/interact.ts';
</script>

<!-- ============ CTA ============ -->
<section class="section">
	<div class="cta" use:reveal>
		<div class="cta-hex" aria-hidden="true">
			<svg viewBox="0 0 64 64"><path d="M32 3l25 14.5v29L32 61 7 46.5v-29z" /></svg>
			<svg viewBox="0 0 64 64" class="h2"><path d="M32 3l25 14.5v29L32 61 7 46.5v-29z" /></svg>
		</div>
		<h2>Включете се <span class="serif honey-text">сега</span>.</h2>
		<p class="muted">Отнема секунда. Можете да спрете по всяко време.</p>
		<a class="button lg" href={resolve('/worker')} use:magnetic>
			Включи това устройство <Icon name="arrow" size={18} />
		</a>
	</div>
</section>

<style>
	/* ---- CTA ---- */
	.cta {
		position: relative;
		isolation: isolate;
		display: grid;
		justify-items: center;
		text-align: center;
		padding: clamp(var(--s-7), 9vw, var(--s-10)) var(--s-5);
	}
	.cta-hex {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		pointer-events: none;
		z-index: -1;
	}
	.cta-hex svg {
		position: absolute;
		width: min(560px, 90vw);
		height: auto;
		animation: turn 60s linear infinite;
	}
	.cta-hex svg.h2 {
		width: min(400px, 70vw);
		animation-duration: 40s;
		animation-direction: reverse;
	}
	.cta-hex path {
		fill: none;
		stroke: color-mix(in srgb, var(--brand) 22%, transparent);
		stroke-width: 0.4;
	}
	.cta-hex::before {
		content: '';
		width: min(420px, 80vw);
		aspect-ratio: 1;
		border-radius: 50%;
		background: radial-gradient(
			closest-side,
			color-mix(in srgb, var(--brand) 16%, transparent),
			transparent
		);
		filter: blur(10px);
	}
	@keyframes turn {
		to {
			rotate: 360deg;
		}
	}
	.cta p {
		font-size: var(--text-lg);
		margin-bottom: var(--s-6);
	}
	@media (max-width: 760px) {
		.cta {
			padding: var(--s-7) 0 var(--s-4);
		}
		.cta .button {
			width: 100%;
		}
	}
</style>
