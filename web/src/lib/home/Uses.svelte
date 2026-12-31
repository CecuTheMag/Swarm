<script lang="ts">
	import { resolve } from '$app/paths';
	import Icon from '#lib/ui/Icon.svelte';
	import { reveal } from '#lib/ui/reveal.ts';
	import { inview } from '#lib/ui/interact.ts';
	import { rail } from '#lib/ui/rail.ts';

	// What people use it for today, the two that save a school the most work first.
	const uses: { kind: 'week' | 'speech' | 'text' | 'nn' | 'dna'; title: string; text: string }[] = [
		{
			kind: 'week',
			title: 'Седмично разписание на училището',
			text: 'Въвеждате учители, паралелки, стаи и отсъствия. Устройствата търсят заедно вариант без застъпвания и с малко дупки, а вие местите часове на ръка и печатате готовото.'
		},
		{
			kind: 'speech',
			title: 'Запис в текст',
			text: 'Урок, интервю или събрание става текст или субтитри. Записът се обработва само от компютрите на вашата мрежа и се изтрива от сървъра, щом текстът е готов.'
		},
		{
			kind: 'text',
			title: 'Текстове с ИИ',
			text: 'Езиков модел преразказва, редактира и превежда много текстове наведнъж, направо на вашите компютри.'
		},
		{
			kind: 'nn',
			title: 'Обучение на невронни мрежи',
			text: 'Десетки обучения с различни настройки наведнъж, с класация на живо. Най-добрият модел се изтегля.'
		},
		{
			kind: 'dna',
			title: 'Гени и белтъци',
			text: 'Търсене на най-близките последователности в голяма база с точния алгоритъм на Смит и Уотърман.'
		}
	];

	function mulberry(seed: number) {
		return () => {
			seed |= 0;
			seed = (seed + 0x6d2b79f5) | 0;
			let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
			t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
			return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
		};
	}
	// The timetable card: five days of six lessons that find their places one by one.
	const lessons = Array.from({ length: 30 }, (_, i) => {
		const r = mulberry(i + 3);
		return { i, tone: Math.floor(r() * 4), at: Math.floor(r() * 2600), free: i > 24 && r() < 0.6 };
	});
	const days = ['пн', 'вт', 'ср', 'чт', 'пт'];
	// The speech card: a voice's loudness, louder in the middle of each phrase.
	const voice = Array.from({ length: 44 }, (_, i) => {
		const phrase = Math.abs(Math.sin((i / 44) * Math.PI * 3));
		return { i, h: 8 + phrase * (34 + mulberry(i + 11)() * 50) };
	});
	// The alignment card: two sequences, one letter apart in two places.
	const strands = ['GATTACAGCTTA', 'GATCACAGC-TA'].map((s) => [...s]);
</script>

<!-- ============ Uses ============ -->
<section class="section">
	<div class="section-head" use:reveal>
		<span class="eyebrow">02 · Приложения</span>
		<h2>Истинска работа, а не <span class="serif">демонстрация</span>.</h2>
	</div>
	<div class="uses" use:rail>
		{#each uses as u, i (u.title)}
			<article class="card spot use" use:reveal={i * 80} use:inview>
				<div class="art kind-{u.kind}" aria-hidden="true">
					{#if u.kind === 'week'}
						<div class="week mono">
							{#each days as d (d)}<span class="day">{d}</span>{/each}
							{#each lessons as l (l.i)}
								<span class="lesson t{l.tone}" class:free={l.free} style:--d="{l.at}ms"></span>
							{/each}
						</div>
					{:else if u.kind === 'speech'}
						<div class="speech">
							<div class="voice">
								{#each voice as v (v.i)}
									<i style:height="{v.h}%" style:--d="{v.i * 70}ms"></i>
								{/each}
							</div>
							<p class="line" style:--d="0ms"><b class="mono">00:04</b> Днес ще говорим за</p>
							<p class="line" style:--d="1100ms">
								<b class="mono">00:07</b> светлината и цветовете.
							</p>
						</div>
					{:else if u.kind === 'text'}
						<div class="pages">
							{#each [0, 1, 2] as k (k)}
								<div class="sheet" style:--d="{k * 450}ms"><i></i><i></i><i></i><i></i></div>
							{/each}
						</div>
					{:else if u.kind === 'dna'}
						<div class="dna mono">
							{#each strands as strand, row (row)}
								{#each strand as base, k (k)}
									<span class:same={strands[0][k] === strands[1][k]} style:--d="{k * 160}ms">
										{base}
									</span>
								{/each}
							{/each}
						</div>
					{:else}
						<svg viewBox="0 0 120 80" class="nn">
							{#each [20, 40, 60] as y1 (y1)}
								{#each [12, 30, 50, 68] as y2 (y2)}
									<line x1="14" {y1} x2="60" {y2} />
								{/each}
							{/each}
							{#each [12, 30, 50, 68] as y1 (y1)}
								{#each [28, 52] as y2 (y2)}
									<line x1="60" {y1} x2="106" {y2} />
								{/each}
							{/each}
							{#each [20, 40, 60] as y (y)}<circle cx="14" cy={y} r="5" />{/each}
							{#each [12, 30, 50, 68] as y, k (y)}<circle
									cx="60"
									cy={y}
									r="5"
									class="hidden-unit"
									style:--d="{k * 300}ms"
								/>{/each}
							{#each [28, 52] as y (y)}<circle cx="106" cy={y} r="5" class="out" />{/each}
						</svg>
					{/if}
				</div>
				<h3>{u.title}</h3>
				<p class="muted">{u.text}</p>
			</article>
		{/each}
	</div>
	<p class="more-uses muted" use:reveal>
		И още: опити за час като епидемия и махало, играта „Познай белтъка“ по биология, код, проверен с
		тестове, ваши собствени програми, реалистични изображения и числото π.
		<a class="more-link" href={resolve('/guide#jobs')}>
			Всички задачи <Icon name="arrow" size={16} />
		</a>
	</p>
</section>

<style>
	.use p {
		margin: 0;
	}
	/* ---- Uses: cards with a small working picture each ---- */
	.uses {
		display: grid;
		grid-template-columns: repeat(6, minmax(0, 1fr));
		gap: var(--s-4);
	}
	/* Two wide cards, then three. */
	.use {
		grid-column: span 2;
	}
	.use:nth-child(-n + 2) {
		grid-column: span 3;
	}
	.more-uses {
		margin: var(--s-5) 0 0;
	}
	.more-uses .more-link {
		margin: 0 0 0 var(--s-2);
	}
	.use {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		align-content: start;
		gap: var(--s-2);
		padding: var(--s-4) var(--s-4) var(--s-5);
		overflow: hidden;
		transition:
			transform var(--slow) var(--ease),
			box-shadow var(--slow) var(--ease);
	}
	@media (hover: hover) {
		.use:hover {
			transform: translateY(-4px);
			box-shadow:
				inset 0 1px 0 var(--glass-highlight),
				var(--shadow-lg);
		}
	}
	.use h3,
	.use p {
		padding: 0 var(--s-2);
	}
	.use h3 {
		display: flex;
		align-items: center;
		gap: var(--s-2);
		flex-wrap: wrap;
		margin: var(--s-3) 0 0;
	}
	/* Full width in every card: a grid item with an aspect ratio would otherwise shrink to
	its content, and the headings below would no longer line up. */
	.art {
		position: relative;
		width: 100%;
		aspect-ratio: 16 / 10;
		border-radius: 14px;
		overflow: hidden;
		background:
			radial-gradient(
				80% 80% at 50% 30%,
				color-mix(in srgb, var(--brand) 9%, transparent),
				transparent
			),
			var(--surface-2);
		border: 1px solid var(--border);
		display: grid;
		place-items: center;
	}
	/* Timetable: lessons land in the week, a colour a subject. */
	.week {
		position: absolute;
		inset: 9% 12%;
		display: grid;
		grid-template-columns: repeat(5, 1fr);
		grid-template-rows: auto repeat(6, 1fr);
		gap: 5px;
	}
	.day {
		font-size: 0.7rem;
		color: var(--muted);
		text-align: center;
	}
	.lesson {
		border-radius: 5px;
		background: color-mix(in srgb, var(--brand) var(--tone), var(--surface-2));
		border: 1px solid color-mix(in srgb, var(--brand) 40%, transparent);
	}
	.lesson.t0 {
		--tone: 14%;
	}
	.lesson.t1 {
		--tone: 34%;
	}
	.lesson.t2 {
		--tone: 58%;
	}
	.lesson.t3 {
		--tone: 82%;
	}
	.lesson.free {
		background: transparent;
		border: 1px dashed var(--border-strong);
	}
	.use:global(.inview) .lesson:not(.free) {
		animation: land 7s var(--ease) var(--d) infinite backwards;
	}
	@keyframes land {
		0% {
			opacity: 0;
			transform: translateY(-10px) scale(0.9);
		}
		6%,
		88% {
			opacity: 1;
			transform: none;
		}
		96%,
		100% {
			opacity: 0;
		}
	}
	/* Speech: a voice, and the words it becomes. */
	.speech {
		position: absolute;
		inset: 10% 10%;
		display: grid;
		grid-template-rows: minmax(0, 1fr) auto auto;
		gap: 6px;
	}
	.voice {
		display: flex;
		align-items: center;
		gap: 2px;
	}
	.voice i {
		flex: 1;
		border-radius: 3px;
		background: color-mix(in srgb, var(--brand) 70%, transparent);
	}
	.use:global(.inview) .voice i {
		animation: speak 3.1s ease-in-out var(--d) infinite;
	}
	@keyframes speak {
		0%,
		30%,
		100% {
			opacity: 0.35;
		}
		12% {
			opacity: 1;
		}
	}
	.use .line {
		padding: 5px 10px;
		border-radius: 8px;
		background: var(--bg-elevated);
		border: 1px solid var(--border);
		font-size: 0.8125rem;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.line b {
		margin-right: 6px;
		font-size: 0.72rem;
		font-weight: 500;
		color: var(--brand-ink);
	}
	.use:global(.inview) .line {
		animation: land 7s var(--ease) var(--d) infinite backwards;
	}
	/* Texts: sheets written line by line. */
	.pages {
		display: flex;
		gap: 10px;
		height: 66%;
	}
	.sheet {
		display: grid;
		align-content: center;
		gap: 8px;
		width: 62px;
		padding: 10px;
		border-radius: 8px;
		background: var(--bg-elevated);
		border: 1px solid var(--border-strong);
	}
	.sheet i {
		height: 4px;
		border-radius: 2px;
		background: var(--brand);
		transform-origin: left;
	}
	.sheet i:nth-child(3n) {
		width: 70%;
	}
	.use:global(.inview) .sheet i {
		animation: write 5s var(--ease) var(--d) infinite backwards;
	}
	@keyframes write {
		0% {
			transform: scaleX(0);
		}
		22%,
		100% {
			transform: none;
		}
	}
	/* Sequences: letters that match light up. */
	.dna {
		display: grid;
		grid-template-columns: repeat(12, 1fr);
		gap: 6px 2px;
		width: 88%;
		font-size: 0.875rem;
		text-align: center;
	}
	.dna span {
		padding: 4px 0;
		border-radius: 5px;
		color: var(--muted);
	}
	.dna .same {
		color: var(--brand-ink);
		background: color-mix(in srgb, var(--brand) 16%, transparent);
	}
	.use:global(.inview) .dna .same {
		animation: match 4s var(--ease) var(--d) infinite;
	}
	@keyframes match {
		0%,
		100% {
			background: transparent;
		}
		15%,
		85% {
			background: color-mix(in srgb, var(--brand) 16%, transparent);
		}
	}
	/* A small network: signals run along its edges. */
	.nn {
		position: absolute;
		inset: 0;
		margin: auto;
		width: 78%;
		height: 82%;
	}
	.nn line {
		stroke: var(--border-strong);
		stroke-width: 0.8;
		stroke-dasharray: 3 5;
	}
	.use:global(.inview) .nn line {
		stroke: color-mix(in srgb, var(--brand) 45%, transparent);
		animation: signal 1.4s linear infinite;
	}
	@keyframes signal {
		to {
			stroke-dashoffset: -16;
		}
	}
	.nn circle {
		fill: var(--bg-elevated);
		stroke: var(--brand);
		stroke-width: 1.4;
	}
	.nn .hidden-unit {
		animation: fire 1.2s var(--ease) var(--d) infinite alternate;
	}
	.nn .out {
		fill: var(--brand);
	}
	@keyframes fire {
		to {
			fill: var(--brand);
		}
	}
	@media (max-width: 760px) {
		.uses .use {
			width: 82%;
		}
	}
</style>
