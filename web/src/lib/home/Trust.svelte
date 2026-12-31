<script lang="ts">
	import { resolve } from '$app/paths';
	import Icon from '#lib/ui/Icon.svelte';
	import { reveal } from '#lib/ui/reveal.ts';
	import { inview, tilt } from '#lib/ui/interact.ts';
</script>

<!-- ============ Trust ============ -->
<section class="section split">
	<div use:reveal>
		<span class="eyebrow">04 · Проверка</span>
		<h2>Никой не може да <span class="serif">подправи</span> резултата.</h2>
		<p class="muted">
			Всеки може да се включи, значи всеки може и да опита да мами. Затова отговорите на новите
			устройства се сверяват с тези на други. С много верни отговори устройството печели доверие и
			се проверява по-рядко, без да знае кога. Всички получават и задачи с вече известен отговор.
			Онези, които грешат, биват блокирани, а работата им се изчислява наново.
		</p>
		<a class="more-link" href={resolve('/verify')}>
			Проверете сами, на своето устройство <Icon name="arrow" size={16} />
		</a>
	</div>
	<div class="card verdict" use:reveal={100} use:inview use:tilt={4}>
		<div class="verdict-head mono" aria-hidden="true">
			<span><i></i><i></i><i></i></span>
			<span>кворум · част №4182</span>
		</div>
		<div class="verdict-row r1">
			<span class="badge ok"><Icon name="check" size={14} /> съвпада</span>
			<span>Телефон · Видеокарта</span>
			<code class="hash">a3f9…e1</code>
		</div>
		<div class="verdict-row r2">
			<span class="badge ok"><Icon name="check" size={14} /> съвпада</span>
			<span>Лаптоп · Процесор</span>
			<code class="hash">a3f9…e1</code>
		</div>
		<div class="verdict-row caught r3">
			<span class="badge bad"><Icon name="close" size={14} /> блокиран</span>
			<span>Измамник · 3 грешни резултата</span>
			<code class="hash">07c2…9b</code>
		</div>
		<p class="muted small">Така изглежда проверката на живо по време на демонстрация.</p>
	</div>
</section>

<style>
	/* ---- Trust: a verdict console that plays through ---- */
	.split {
		display: grid;
		grid-template-columns: minmax(0, 1.1fr) minmax(0, 1fr);
		gap: var(--s-8);
		align-items: center;
	}
	.split p {
		font-size: var(--text-lg);
		line-height: 1.55;
	}
	.verdict {
		display: grid;
		padding: 0 var(--s-5) var(--s-4);
		overflow: hidden;
	}
	.verdict-head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		margin: 0 calc(-1 * var(--s-5));
		padding: 12px var(--s-5);
		border-bottom: 1px solid var(--border);
		background: var(--fill);
		color: var(--faint);
		font-size: 0.6875rem;
		letter-spacing: 0.08em;
		text-transform: uppercase;
	}
	.verdict-head i {
		display: inline-block;
		width: 9px;
		height: 9px;
		margin-right: 5px;
		border-radius: 50%;
		background: var(--border-strong);
	}
	.verdict-row {
		display: grid;
		grid-template-columns: auto 1fr auto;
		align-items: center;
		gap: var(--s-3);
		padding: var(--s-4) 0;
		border-bottom: 1px solid var(--border);
		font-size: var(--text-sm);
		font-weight: 500;
	}
	.hash {
		color: var(--faint);
		font-size: 0.75rem;
	}
	.verdict-row.caught {
		color: var(--bad);
	}
	.verdict-row.caught .hash {
		color: var(--bad);
		text-decoration: line-through;
	}
	/* Played once each time it comes into view. */
	:global(.js) .verdict .verdict-row {
		opacity: 0;
		transform: translateX(-10px);
	}
	.verdict:global(.inview) .verdict-row {
		animation: row-in 600ms var(--ease) forwards;
	}
	.verdict:global(.inview) .r2 {
		animation-delay: 500ms;
	}
	.verdict:global(.inview) .r3 {
		animation:
			row-in 600ms var(--ease) 1100ms forwards,
			caught 520ms var(--ease) 1800ms;
	}
	@keyframes row-in {
		to {
			opacity: 1;
			transform: none;
		}
	}
	@keyframes caught {
		20%,
		60% {
			transform: translateX(-5px);
			background: var(--bad-soft);
		}
		40%,
		80% {
			transform: translateX(5px);
		}
	}
	.verdict .small {
		font-size: var(--text-xs);
		line-height: 1.45;
		margin: var(--s-3) 0 0;
	}
	@media (max-width: 1040px) {
		.split {
			grid-template-columns: 1fr;
			gap: var(--s-6);
		}
	}
	@media (max-width: 760px) {
		.split {
			gap: var(--s-4);
		}
		.verdict-row {
			grid-template-columns: auto 1fr;
		}
		.hash {
			display: none;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		:global(.js) .verdict .verdict-row {
			opacity: 1;
			transform: none;
		}
	}
</style>
