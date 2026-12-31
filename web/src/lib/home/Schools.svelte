<script lang="ts">
	import { onDestroy } from 'svelte';
	import { resolve } from '$app/paths';
	import Icon from '#lib/ui/Icon.svelte';
	import { reveal } from '#lib/ui/reveal.ts';
	import { inview } from '#lib/ui/interact.ts';

	// The school lab after the last bell: a day passing on a clock, desks waking at four.
	let labHour = $state(13);
	let labTimer: ReturnType<typeof setInterval> | undefined;
	function runLab(on: boolean) {
		clearInterval(labTimer);
		if (!on) return;
		if (matchMedia('(prefers-reduced-motion: reduce)').matches) {
			labHour = 20;
			return;
		}
		labTimer = setInterval(() => (labHour = labHour >= 23 ? 13 : labHour + 1), 900);
	}
	onDestroy(() => clearInterval(labTimer));
	const desks = Array.from({ length: 24 }, (_, i) => i);
	const desksOn = $derived(labHour < 16 ? 0 : Math.min(24, (labHour - 15) * 4));
</script>

<!-- ============ Schools ============ -->
<section class="section">
	<div class="schools card spot" use:reveal>
		<div class="schools-copy">
			<span class="eyebrow">06 · Училища</span>
			<h2>Компютърният кабинет работи и след последния час.</h2>
			<p class="muted">
				Училищните компютри стоят без работа по-голямата част от денонощието. С приложението Рояк те
				смятат, докато никой не ги ползва, и спират, щом някой седне пред тях. На Windows се
				инсталира без администраторски права, а където и това не може, стига отворена страница.
			</p>
			<div class="ways">
				<a class="button" href={resolve('/download')}>Изтегли приложението</a>
				<a class="more-link" href={resolve('/guide#app')}>
					Как се добавя кабинет <Icon name="arrow" size={16} />
				</a>
			</div>
		</div>
		<div
			class="lab"
			aria-hidden="true"
			use:inview={{ onenter: () => runLab(true), onleave: () => runLab(false) }}
		>
			<div class="lab-clock mono">
				<span class="tnum">{String(labHour).padStart(2, '0')}:00</span>
				<span class="lab-state">{labHour < 16 ? 'учебни часове' : 'кабинетът смята'}</span>
			</div>
			<div class="desks">
				{#each desks as d (d)}
					<span class="desk" class:on={d < desksOn} style:--d="{(d % 4) * 60}ms"></span>
				{/each}
			</div>
		</div>
	</div>
</section>

<style>
	/* ---- Schools: the lab after the last bell ---- */
	.schools {
		display: grid;
		grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
		gap: var(--s-7);
		align-items: center;
		padding: clamp(var(--s-5), 5vw, var(--s-8));
		border-radius: var(--radius-xl);
	}
	.schools h2 {
		font-size: clamp(1.75rem, 1.1rem + 2.2vw, 2.6rem);
	}
	.schools p {
		margin: 0;
		max-width: 56ch;
	}
	.ways {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--s-3) var(--s-5);
		margin-top: var(--s-5);
	}
	.ways .more-link {
		margin: 0;
	}
	.lab {
		display: grid;
		gap: var(--s-4);
		padding: var(--s-5);
		border-radius: var(--radius-lg);
		background: var(--surface-2);
		border: 1px solid var(--border);
	}
	.lab-clock {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--s-3);
	}
	.lab-clock .tnum {
		font-size: 2rem;
		letter-spacing: -0.04em;
		color: var(--text);
	}
	.lab-state {
		font-size: 0.6875rem;
		letter-spacing: 0.1em;
		text-transform: uppercase;
		color: var(--brand-ink);
	}
	/* Rows interlock like a comb: each row overlaps the one above by a quarter cell, and
	every other row is shifted half a cell. */
	.desks {
		display: grid;
		grid-template-columns: repeat(8, 1fr);
		gap: 0 6px;
		padding-right: calc((100% - 42px) / 16 + 3px);
	}
	.desk {
		aspect-ratio: 1 / 1.1547;
		clip-path: var(--hex);
		background: var(--fill-strong);
		transition:
			background-color var(--slow) var(--ease) var(--d),
			box-shadow var(--slow) var(--ease);
	}
	.desk:nth-child(16n + 9),
	.desk:nth-child(16n + 10),
	.desk:nth-child(16n + 11),
	.desk:nth-child(16n + 12),
	.desk:nth-child(16n + 13),
	.desk:nth-child(16n + 14),
	.desk:nth-child(16n + 15),
	.desk:nth-child(16n + 16) {
		translate: calc(50% + 3px) 0;
	}
	.desk {
		margin-bottom: calc(-28.87% + 5px);
	}
	.desk:nth-last-child(-n + 8) {
		margin-bottom: 0;
	}
	.desk.on {
		background: var(--brand);
	}
	@media (max-width: 1040px) {
		.schools {
			grid-template-columns: 1fr;
			gap: var(--s-6);
		}
	}
	@media (max-width: 760px) {
		.schools {
			padding: var(--s-5);
			gap: var(--s-5);
		}
	}
</style>
