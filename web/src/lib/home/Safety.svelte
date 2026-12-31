<script lang="ts">
	import { onMount } from 'svelte';
	import Icon, { type IconName } from '#lib/ui/Icon.svelte';
	import { reveal } from '#lib/ui/reveal.ts';

	// Phones show the safety promises as rows that open on a tap; from 761 px they are
	// a grid that is always open (and open without JavaScript too).
	let wide = $state(true);
	onMount(() => {
		const query = matchMedia('(min-width: 761px)');
		const sync = () => (wide = query.matches);
		sync();
		query.addEventListener('change', sync);
		return () => query.removeEventListener('change', sync);
	});
	function keepOpen(event: Event) {
		const details = event.currentTarget as HTMLDetailsElement;
		if (wide && !details.open) details.open = true;
	}

	const safety: { icon: IconName; title: string; text: string }[] = [
		{
			icon: 'power',
			title: 'Вие избирате мощността',
			text: 'От 25 до 100 %. Устройството почива между задачите и не прегрява.'
		},
		{
			icon: 'eye',
			title: 'Спира, когато го оставите',
			text: 'Превключите ли към друго приложение или заключите екрана, изчисленията спират сами.'
		},
		{
			icon: 'battery',
			title: 'Пази батерията',
			text: 'Където браузърът показва батерията, Рояк спира под 30 % и продължава, щом телефонът се зарежда.'
		},
		{
			icon: 'lock',
			title: 'Без лични данни',
			text: 'Не питаме за име, имейл или профил. Пазим само случаен номер на устройството, за да знаем на кого да вярваме.'
		},
		{
			icon: 'shield',
			title: 'Само проверен код',
			text: 'Изпълняват се единствено одобрени изчислителни шаблони, сверени по контролна сума.'
		},
		{
			icon: 'code',
			title: 'Отворен код',
			text: 'Всичко е публично с лиценз GPL-3.0: всеки може да провери как работи.'
		}
	];
</script>

<!-- ============ Safety ============ -->
<section id="safety" class="section">
	<div class="safety card" use:reveal>
		<div class="safety-mark" aria-hidden="true">
			<svg viewBox="0 0 64 64"><path d="M32 3l25 14.5v29L32 61 7 46.5v-29z" /></svg>
		</div>
		<div class="section-head">
			<span class="eyebrow">03 · Безопасност</span>
			<h2>Вашето устройство остава <span class="serif honey-text">ваше</span>.</h2>
			<p class="muted">
				Рояк взема само толкова, колкото позволите, и спира в момента, в който поискате.
			</p>
		</div>
		<ul class="safety-grid">
			{#each safety as s (s.title)}
				<li>
					<details open={wide} ontoggle={keepOpen}>
						<summary>
							<span class="hexicon"><Icon name={s.icon} size={18} /></span>
							<h3>{s.title}</h3>
							<span class="chev" aria-hidden="true"><Icon name="chevron" size={18} /></span>
						</summary>
						<p class="muted">{s.text}</p>
					</details>
				</li>
			{/each}
		</ul>
	</div>
</section>

<style>
	/* ---- Safety ---- */
	.safety {
		position: relative;
		overflow: hidden;
		padding: clamp(var(--s-5), 5vw, var(--s-8));
		border-radius: var(--radius-xl);
	}
	.safety-mark {
		position: absolute;
		top: -60px;
		right: -60px;
		width: 340px;
		opacity: 0.6;
		pointer-events: none;
	}
	.safety-mark path {
		fill: none;
		stroke: color-mix(in srgb, var(--brand) 22%, transparent);
		stroke-width: 0.5;
	}
	.safety-grid {
		position: relative;
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: var(--s-6) var(--s-6);
	}
	.safety-grid summary {
		display: flex;
		gap: var(--s-3);
		align-items: center;
		list-style: none;
	}
	.safety-grid summary::-webkit-details-marker {
		display: none;
	}
	.hexicon {
		flex: none;
		display: grid;
		place-items: center;
		width: 38px;
		height: 43.9px;
		clip-path: var(--hex);
		background: var(--brand-soft);
		color: var(--brand-ink);
	}
	.safety-grid details > p {
		padding-left: 50px;
	}
	.chev {
		display: none;
	}
	/* From 761 px the promises are always open: the summary is a plain heading. */
	@media (min-width: 761px) {
		.safety-grid summary {
			pointer-events: none;
		}
	}
	.safety-grid h3 {
		font-size: var(--text-md);
		letter-spacing: -0.015em;
		margin: 0;
	}
	.safety-grid p {
		margin: 0;
		font-size: var(--text-sm);
		line-height: 1.5;
	}
	@media (max-width: 1040px) {
		.safety-grid {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
	}
	@media (max-width: 760px) {
		/* Safety: a grouped list; each promise opens on a tap. */
		.safety {
			padding: var(--s-5) 0 var(--s-2);
			border-radius: var(--radius-lg);
		}
		.safety-mark {
			display: none;
		}
		.safety .section-head {
			padding: 0 var(--s-5);
		}
		.safety-grid {
			display: block;
		}
		.safety-grid li {
			border-top: 1px solid var(--border);
		}
		.safety-grid summary {
			min-height: 60px;
			padding: var(--s-2) var(--s-5);
			cursor: pointer;
			-webkit-tap-highlight-color: transparent;
			transition: background-color var(--fast) var(--ease);
		}
		.safety-grid summary:active {
			background: var(--fill);
		}
		.hexicon {
			width: 32px;
			height: 37px;
		}
		.safety-grid h3 {
			flex: 1;
		}
		.chev {
			display: inline-flex;
			color: var(--faint);
			transition: transform var(--base) var(--ease);
		}
		details[open] .chev {
			transform: rotate(90deg);
		}
		.safety-grid details > p {
			padding: 0 var(--s-5) var(--s-4) calc(var(--s-5) + 44px);
		}
	}
</style>
