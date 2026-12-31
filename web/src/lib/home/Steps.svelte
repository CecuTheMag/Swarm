<script lang="ts">
	import Icon, { type IconName } from '#lib/ui/Icon.svelte';
	import { reveal } from '#lib/ui/reveal.ts';
	import { inview } from '#lib/ui/interact.ts';
	import { rail } from '#lib/ui/rail.ts';

	const steps: { icon: IconName; title: string; text: string }[] = [
		{
			icon: 'phone',
			title: 'Отворете страницата',
			text: 'Сканирайте QR кода или отворете „Включи се“ на телефон или компютър. Нищо не се инсталира.'
		},
		{
			icon: 'bolt',
			title: 'Устройството помага',
			text: 'Получава малки части от голяма задача и ги изчислява с видеокартата, а ако няма такава, с процесора.'
		},
		{
			icon: 'check',
			title: 'Резултатът се проверява',
			text: 'Отговорите на ново устройство се сверяват с тези на друго. Доказалите се устройства се проверяват от време на време, без да знаят кога.'
		}
	];
</script>

<!-- ============ How ============ -->
<section id="how" class="section">
	<div class="section-head" use:reveal>
		<span class="eyebrow">01 · Как работи</span>
		<h2>Три стъпки. <span class="serif">Никакви</span> настройки.</h2>
		<p class="muted">
			Голямата задача се разделя на хиляди малки части. Всяко включено устройство взема по няколко,
			изчислява ги и връща резултата.
		</p>
	</div>
	<ol class="steps" use:inview={{ once: true }} use:rail>
		{#each steps as s, i (s.title)}
			<li class="step" style:--i={i}>
				<span class="node" aria-hidden="true">
					<svg viewBox="0 0 64 64"><path d="M32 3l25 14.5v29L32 61 7 46.5v-29z" /></svg>
					<Icon name={s.icon} size={24} />
				</span>
				<span class="step-no mono" aria-hidden="true">0{i + 1}</span>
				<h3>{s.title}</h3>
				<p class="muted">{s.text}</p>
			</li>
		{/each}
	</ol>
</section>

<style>
	/* ---- Steps: three cells on a honey line that fills as it comes into view ---- */
	.steps {
		position: relative;
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: var(--s-6);
	}
	.steps::before,
	.steps::after {
		content: '';
		position: absolute;
		top: 32px;
		left: 32px;
		right: calc(33.3% - 32px);
		height: 2px;
		background: var(--border-strong);
	}
	.steps::after {
		background: linear-gradient(90deg, var(--brand-deep), var(--brand), var(--brand-strong));
		box-shadow: 0 0 14px var(--brand-glow);
		transform-origin: left;
		transform: scaleX(0);
		transition: transform 1.6s var(--ease-in-out) 0.2s;
	}
	.steps:global(.inview)::after {
		transform: scaleX(1);
	}
	.step {
		position: relative;
		z-index: 1;
	}
	.node {
		position: relative;
		display: grid;
		place-items: center;
		width: 64px;
		height: 64px;
		margin-bottom: var(--s-5);
		color: var(--muted);
		transition: color var(--slow) var(--ease) calc(0.3s + var(--i) * 0.55s);
	}
	.node svg {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
	}
	.node path {
		fill: var(--bg-elevated);
		stroke: var(--border-strong);
		stroke-width: 1.5;
		transition:
			fill var(--slow) var(--ease) calc(0.3s + var(--i) * 0.55s),
			stroke var(--slow) var(--ease) calc(0.3s + var(--i) * 0.55s);
	}
	.node > :global(svg:last-child) {
		position: relative;
	}
	.steps:global(.inview) .node {
		color: var(--on-brand);
	}
	.steps:global(.inview) .node path {
		fill: var(--brand);
		stroke: var(--brand-strong);
	}
	.step-no {
		display: block;
		margin-bottom: var(--s-2);
		color: var(--brand-ink);
		font-size: 0.75rem;
		letter-spacing: 0.1em;
	}
	.step h3 {
		margin-bottom: var(--s-2);
	}
	.step p {
		margin: 0;
	}
	@media (max-width: 760px) {
		.steps::before,
		.steps::after {
			display: none;
		}
		.step {
			width: 80%;
			padding: var(--s-5);
			border-radius: var(--radius-lg);
			background: var(--bg-elevated);
			border: 1px solid var(--border);
			box-shadow: var(--shadow-sm);
		}
		.node {
			width: 52px;
			height: 52px;
			margin-bottom: var(--s-4);
		}
	}
</style>
