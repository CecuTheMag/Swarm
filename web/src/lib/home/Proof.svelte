<script lang="ts">
	import Num from '#lib/ui/Num.svelte';
	import { reveal } from '#lib/ui/reveal.ts';
	import { rail } from '#lib/ui/rail.ts';

	/** Thousands apart with a thin space, as the page always wrote „1 000“. */
	const grouped = (n: number) => String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, '\u202f');

	const proof: { value: number; unit?: string; label: string }[] = [
		{ value: 1000, label: 'устройства наведнъж в натоварващите тестове' },
		{ value: 3, unit: 'с', label: 'до хванат измамник на живо' },
		{ value: 0, label: 'инсталации и профили за доброволеца' },
		{ value: 1, label: 'докосване, за да се включите' }
	];
</script>

<!-- ============ Proof ============ -->
<section class="proof" aria-label="Измерено" use:rail>
	{#each proof as p, i (p.label)}
		<div class="proof-item" use:reveal={i * 60}>
			<span class="proof-value">
				<Num value={p.value} format={grouped} />{#if p.unit}<small>{p.unit}</small>{/if}
			</span>
			<span class="proof-label">{p.label}</span>
		</div>
	{/each}
</section>

<style>
	/* ================= Proof ================= */
	.proof {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		border-top: 1px solid var(--border);
		border-bottom: 1px solid var(--border);
	}
	.proof-item {
		position: relative;
		display: grid;
		align-content: start;
		gap: 8px;
		padding: var(--s-6) var(--s-5);
		line-height: 1.4;
	}
	.proof-item + .proof-item {
		border-left: 1px solid var(--border);
	}
	.proof-item::before {
		content: '';
		position: absolute;
		top: -5px;
		left: var(--s-5);
		width: 9px;
		height: 10.4px;
		clip-path: var(--hex);
		background: var(--brand);
	}
	.proof-value {
		font-family: var(--font-display);
		font-size: clamp(2.25rem, 1.4rem + 2.4vw, 3.5rem);
		font-weight: 600;
		letter-spacing: -0.05em;
		line-height: 1;
		font-variant-numeric: tabular-nums;
		font-variation-settings: 'SHRP' 60;
	}
	.proof-value small {
		margin-left: 0.12em;
		font-size: 0.5em;
		color: var(--brand-ink);
		letter-spacing: -0.02em;
	}
	.proof-label {
		color: var(--muted);
		font-size: var(--text-sm);
		max-width: 22ch;
	}
	@media (max-width: 1040px) {
		.proof {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
		.proof-item:nth-child(3) {
			border-left: 0;
		}
		.proof-item:nth-child(n + 3) {
			border-top: 1px solid var(--border);
		}
	}
	@media (max-width: 760px) {
		.proof {
			margin-top: var(--s-6);
			padding-top: 6px;
			padding-bottom: var(--s-1);
			border: 0;
		}
		.proof-item,
		.proof-item + .proof-item {
			width: 10rem;
			padding: var(--s-4);
			border-radius: var(--radius);
			background: var(--bg-elevated);
			border: 1px solid var(--border);
			font-size: var(--text-xs);
		}
		.proof-item::before {
			left: var(--s-4);
		}
		.proof-value {
			font-size: 2rem;
		}
		.proof-label {
			font-size: var(--text-xs);
		}
	}
</style>
