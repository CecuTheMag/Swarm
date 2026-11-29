<script lang="ts">
	import { fly } from 'svelte/transition';
	import { secrets } from './secrets.svelte.ts';
</script>

<div class="toasts" aria-live="polite">
	{#each secrets.toasts as t (t.id)}
		<button
			class="toast"
			class:secret={t.tone === 'secret'}
			onclick={() => secrets.dismiss(t.id)}
			in:fly={{ y: -16, duration: 420 }}
			out:fly={{ y: -10, duration: 240 }}
		>
			<span class="cell" aria-hidden="true">
				<svg viewBox="0 0 24 24"><path d="M12 2l8.66 5v10L12 22l-8.66-5V7z" /></svg>
			</span>
			<span class="body">
				<strong>{t.title}</strong>
				<span>{t.text}</span>
			</span>
			{#if t.count}<span class="count">{t.count}</span>{/if}
		</button>
	{/each}
</div>

<style>
	.toasts {
		position: fixed;
		z-index: 96;
		top: max(76px, calc(env(safe-area-inset-top) + 64px));
		left: 50%;
		translate: -50% 0;
		display: grid;
		gap: 8px;
		width: min(440px, calc(100vw - 24px));
		pointer-events: none;
	}
	.toast {
		pointer-events: auto;
		display: flex;
		align-items: center;
		gap: 14px;
		width: 100%;
		min-height: 0;
		padding: 12px 16px 12px 12px;
		border-radius: 20px;
		border: 1px solid color-mix(in srgb, var(--brand) 35%, var(--glass-border));
		background: var(--glass-strong);
		color: var(--text);
		text-align: left;
		white-space: normal;
		font-weight: 400;
		box-shadow:
			inset 0 1px 0 var(--glass-highlight),
			0 18px 50px -18px var(--shade),
			0 0 40px -12px var(--brand-glow);
		-webkit-backdrop-filter: blur(24px) saturate(170%);
		backdrop-filter: blur(24px) saturate(170%);
	}
	.toast::after {
		display: none;
	}
	.cell {
		flex: none;
		display: grid;
		place-items: center;
		width: 38px;
		height: 38px;
	}
	.cell svg {
		width: 38px;
		height: 38px;
		fill: var(--brand);
		filter: drop-shadow(0 0 10px var(--brand-glow));
		animation: spin-in 900ms var(--spring) both;
	}
	@keyframes spin-in {
		from {
			transform: rotate(-120deg) scale(0.4);
		}
	}
	.body {
		display: grid;
		gap: 1px;
		flex: 1;
		min-width: 0;
		font-size: var(--text-xs);
		color: var(--muted);
		line-height: 1.35;
	}
	.body strong {
		color: var(--text);
		font-size: var(--text-sm);
		font-weight: 620;
	}
	.count {
		flex: none;
		font-family: var(--font-mono);
		font-size: 0.75rem;
		color: var(--brand-ink);
		padding: 3px 8px;
		border-radius: var(--pill);
		background: var(--brand-soft);
	}
	@media (max-width: 760px) {
		.toasts {
			top: auto;
			bottom: calc(96px + env(safe-area-inset-bottom));
		}
	}
</style>
