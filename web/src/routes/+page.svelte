<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { LiveDashboard } from '#lib/dashboard/live.svelte.ts';
	import { caughtDevices, unitsPerSecond } from '#lib/dashboard/state.ts';
	import LiveHive from '#lib/ui/LiveHive.svelte';
	import Logo from '#lib/ui/Logo.svelte';
	import Num from '#lib/ui/Num.svelte';
	import Icon, { type IconName } from '#lib/ui/Icon.svelte';
	import { rail } from '#lib/ui/rail.ts';
	import { reveal } from '#lib/ui/reveal.ts';
	import { inview, magnetic, spotlights, tilt } from '#lib/ui/interact.ts';
	import { rate as rateFormat, total } from '#lib/ui/format.ts';
	import type { PlatformStats } from '#lib/protocol/PlatformStats.ts';

	// The public face of the project: what it is, how to join, why it is safe. The hero
	// shows the network as it is right now: every cell is a connected device.
	const live = new LiveDashboard();
	onMount(() => live.start());

	// When no device is online, the hero shows what the swarm has done so far instead of
	// a row of zeros.
	let totals = $state<PlatformStats | null>(null);
	onMount(async () => {
		try {
			const res = await fetch('/api/stats');
			if (res.ok) totals = await res.json();
		} catch {
			// The live counters stay; nothing else depends on the totals.
		}
	});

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
	onDestroy(() => live.stop());
	const workers = $derived(Object.values(live.state.workers));
	const devices = $derived(workers.length);
	const caught = $derived(new Set(caughtDevices(live.state, live.now).map((c) => c.worker.id)));
	const rate = $derived(unitsPerSecond(live.state, live.now));
	const devicesText = (n: number) => (n === 1 ? '1 устройство' : `${n} устройства`);
	const quiet = $derived(devices === 0 && totals !== null && totals.units_decided > 0);
	const statusText = $derived(
		live.connected
			? devices > 0
				? `${devicesText(devices)} в мрежата сега`
				: 'Мрежата е на линия'
			: 'Свързване с мрежата…'
	);

	// A clock on the instrument: the hive is live, and so is the panel.
	let clock = $state('');
	onMount(() => {
		const tick = () =>
			(clock = new Date().toLocaleTimeString('bg-BG', {
				hour: '2-digit',
				minute: '2-digit',
				second: '2-digit'
			}));
		tick();
		const id = setInterval(tick, 1000);
		return () => clearInterval(id);
	});

	/** Thousands apart with a thin space, as the page always wrote „1 000“. */
	const grouped = (n: number) => String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, '\u202f');

	const proof: { value: number; unit?: string; label: string }[] = [
		{ value: 1000, label: 'устройства наведнъж в натоварващите тестове' },
		{ value: 3, unit: 'с', label: 'до хванат измамник на живо' },
		{ value: 0, label: 'инсталации и профили за доброволеца' },
		{ value: 1, label: 'докосване, за да се включите' }
	];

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

	const features: { icon: IconName; title: string; text: string }[] = [
		{
			icon: 'chip',
			title: 'Своя мрежа',
			text: 'Кабинет, лаборатория или екип: устройствата в нея изчисляват само вашите задачи.'
		},
		{
			icon: 'phone',
			title: 'Устройства с един код',
			text: 'Връзка или QR код. Можете да изисквате одобрение за всяко ново устройство.'
		},
		{
			icon: 'pause',
			title: 'Пълен контрол',
			text: 'Пауза на едно или на всички, максимална мощност и работно време, например само след часовете.'
		},
		{
			icon: 'shield',
			title: 'Екип с роли',
			text: 'Собственици, администратори и наблюдатели, поканени с лична връзка.'
		},
		{
			icon: 'code',
			title: 'Програмен интерфейс',
			text: 'Ключове за API: вашите програми пускат задачи и четат резултатите.'
		},
		{
			icon: 'image',
			title: 'На живо',
			text: 'Всяко устройство и всяка задача в реално време и изглед за голям екран.'
		}
	];
	let feature = $state(-1);
	// The rosette: six cells round the mark, pointy-top, touching.
	const R = 44;
	const rosette = features.map((f, i) => {
		const a = (Math.PI / 3) * i - Math.PI / 2 + Math.PI / 6;
		const d = Math.sqrt(3) * R + 8;
		return { ...f, x: Math.cos(a) * d, y: Math.sin(a) * d };
	});
	const hexD = (r: number) =>
		Array.from({ length: 6 }, (_, k) => {
			const a = (Math.PI / 3) * k + Math.PI / 6;
			return `${k ? 'L' : 'M'}${(r * Math.cos(a)).toFixed(2)} ${(r * Math.sin(a)).toFixed(2)}`;
		}).join(' ') + 'Z';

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

<svelte:head>
	<title>Рояк · суперкомпютър от устройствата около нас</title>
</svelte:head>

<main class="home" use:spotlights>
	<!-- ============ Hero ============ -->
	<section class="hero">
		<div class="hero-copy">
			<span class="badge live tnum copy-status" data-testid="home-live">
				<span class="dot pulse"></span>
				{statusText}
			</span>
			<h1 class="display">
				Суперкомпютър от устройствата <span class="serif honey-text accent">около нас</span>.
			</h1>
			<p class="lead">
				Рояк събира свободната мощ на телефони и компютри. С нея едно училище прави седмичното си
				разписание, превръща записи в текст и обучава невронни мрежи. Включвате се с едно докосване,
				без инсталиране.
			</p>
			<div class="actions">
				<a class="button lg primary" href={resolve('/worker')} use:magnetic>
					Включи това устройство <Icon name="arrow" size={18} />
				</a>
				<a class="button lg secondary" href="#organisations">За организации</a>
			</div>
			<p class="tech mono">
				<span>WebGPU</span><i></i><span>WebAssembly</span><i></i><span>без инсталиране</span>
			</p>
		</div>

		<figure class="hero-visual glass">
			<div class="panel-head mono" aria-hidden="true">
				<span><span class="rec"></span>Жива мрежа</span>
				<span class="tnum">{clock}</span>
			</div>
			<div class="hive-wrap"><LiveHive {workers} {caught} /></div>
			<span class="tick tl" aria-hidden="true"></span>
			<span class="tick tr" aria-hidden="true"></span>
			<!-- Phones: the status sits on the field itself (the copy's badge is hidden). -->
			<span class="badge live tnum field-status">
				<span class="dot pulse"></span>
				{live.connected ? 'На живо' : 'Свързване…'}
			</span>
			<figcaption class="hero-card">
				{#if quiet && totals}
					<div class="hero-stat">
						<span class="num" data-testid="home-total-units">{total(totals.units_decided)}</span>
						<span class="muted">проверени части досега</span>
					</div>
					<div class="hero-stat">
						<span class="num">{total(totals.devices)}</span>
						<span class="muted">
							устройства са помагали · <a href={resolve('/worker')}>включете своето</a>
						</span>
					</div>
				{:else}
					<div class="hero-stat">
						<span class="num" data-testid="home-devices">{devices}</span>
						<span class="muted">{devices === 1 ? 'устройство' : 'устройства'} на линия</span>
					</div>
					<div class="hero-stat">
						<span class="num">{rate > 0 ? rateFormat(rate) : '—'}</span>
						<span class="muted">изчислени части в секунда</span>
					</div>
				{/if}
				<ul class="legend mono" aria-label="Легенда">
					<li><i class="k gpu"></i>видеокарта</li>
					<li><i class="k cpu"></i>процесор</li>
					<li><i class="k srv"></i>сървър</li>
					<li><i class="k bad"></i>измамник</li>
				</ul>
			</figcaption>
		</figure>
	</section>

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

	<!-- ============ How ============ -->
	<section id="how" class="section">
		<div class="section-head" use:reveal>
			<span class="eyebrow">01 · Как работи</span>
			<h2>Три стъпки. <span class="serif">Никакви</span> настройки.</h2>
			<p class="muted">
				Голямата задача се разделя на хиляди малки части. Всяко включено устройство взема по
				няколко, изчислява ги и връща резултата.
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
			И още: опити за час като епидемия и махало, играта „Познай белтъка“ по биология, код, проверен
			с тестове, ваши собствени програми, реалистични изображения и числото π.
			<a class="more-link" href={resolve('/guide#jobs')}>
				Всички задачи <Icon name="arrow" size={16} />
			</a>
		</p>
	</section>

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

	<!-- ============ Organisations ============ -->
	<section id="organisations" class="section">
		<div class="section-head" use:reveal>
			<span class="eyebrow">05 · За организации</span>
			<h2>Вашата собствена <span class="serif">мрежа</span> от устройства.</h2>
			<p class="muted">
				Училища, лаборатории и изследователски екипи създават своя мрежа, добавят устройства и ги
				управляват от едно място.
			</p>
		</div>
		<div class="org" use:reveal>
			<svg class="rosette" viewBox="-150 -150 300 300" aria-hidden="true">
				<g class="center">
					<path d={hexD(R)} />
					<g transform="translate(-20 -20)"><Logo size={40} /></g>
				</g>
				{#each rosette as c, i (c.title)}
					<!-- svelte-ignore a11y_no_static_element_interactions -->
					<g
						class="petal"
						class:on={feature === i}
						transform="translate({c.x.toFixed(1)} {c.y.toFixed(1)})"
						style:--i={i}
						onpointerenter={() => (feature = i)}
						onpointerleave={() => (feature = -1)}
					>
						<path d={hexD(R)} />
						<g transform="translate(-11 -11)"><Icon name={c.icon} size={22} /></g>
					</g>
				{/each}
			</svg>
			<ul class="features">
				{#each features as f, i (f.title)}
					<li
						class:on={feature === i}
						onpointerenter={() => (feature = i)}
						onpointerleave={() => (feature = -1)}
					>
						<h3><Icon name={f.icon} size={18} /> {f.title}</h3>
						<p class="muted">{f.text}</p>
					</li>
				{/each}
			</ul>
		</div>
		<div class="org-cta" use:reveal>
			<a class="button lg" href={resolve('/login')}>
				Вход <Icon name="arrow" size={18} />
			</a>
			<span class="muted">
				Нямате профил? <a href={resolve('/access')}>Поискайте достъп</a> и ще получите връзка, с която
				го създавате сами.
			</span>
		</div>
	</section>

	<!-- ============ Schools ============ -->
	<section class="section">
		<div class="schools card spot" use:reveal>
			<div class="schools-copy">
				<span class="eyebrow">06 · Училища</span>
				<h2>Компютърният кабинет работи и след последния час.</h2>
				<p class="muted">
					Училищните компютри стоят без работа по-голямата част от денонощието. С приложението Рояк
					те смятат, докато никой не ги ползва, и спират, щом някой седне пред тях. На Windows се
					инсталира без администраторски права, а където и това не може, стига отворена страница.
				</p>
				<a class="more-link" href={resolve('/guide#app')}>
					Как се добавя кабинет <Icon name="arrow" size={16} />
				</a>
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

	<!-- Phones: what the footer holds elsewhere -->
	<nav class="more" aria-label="Още">
		<h2>Още</h2>
		<ul class="rows">
			<li>
				<a href={resolve('/join')}>
					<Icon name="key" size={20} /><span>Включи се с код</span><Icon name="chevron" size={18} />
				</a>
			</li>
			<li>
				<a href={resolve('/selftest')}>
					<Icon name="check" size={20} /><span>Самопроверка</span><Icon name="chevron" size={18} />
				</a>
			</li>
			<li>
				<a href={resolve('/verify')}>
					<Icon name="check" size={20} /><span>Провери сам</span><Icon name="chevron" size={18} />
				</a>
			</li>
			<li>
				<a href={resolve('/app')}>
					<Icon name="grid" size={20} /><span>Моите мрежи</span><Icon name="chevron" size={18} />
				</a>
			</li>
		</ul>
		<p class="muted fine">
			Доброволен суперкомпютър в браузъра. Отворен код, без инсталиране, без лични данни. ©
			{new Date().getFullYear()} Рояк · GPL-3.0
		</p>
	</nav>
</main>

<style>
	.home {
		padding-top: var(--s-5);
		/* The turning hexagons behind the last call to action never widen the page. */
		overflow-x: clip;
	}

	/* ================= Hero ================= */
	.hero {
		display: grid;
		gap: var(--s-7);
		align-items: center;
		grid-template-columns: minmax(0, 1.08fr) minmax(0, 1fr);
		padding: var(--s-7) 0 var(--s-8);
		min-height: min(78svh, 760px);
	}
	.hero-copy > * {
		animation: rise var(--slower) var(--ease) both;
	}
	.hero-copy > :nth-child(2) {
		animation-delay: 80ms;
	}
	.hero-copy > :nth-child(3) {
		animation-delay: 160ms;
	}
	.hero-copy > :nth-child(4) {
		animation-delay: 240ms;
	}
	.hero-copy > :nth-child(5) {
		animation-delay: 320ms;
	}
	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(18px);
			filter: blur(8px);
		}
	}
	.hero-copy {
		container-type: inline-size;
	}
	/* Sized to its column: „Суперкомпютър“ is about 9 em wide and must never break. */
	.display {
		font-size: min(4.35rem, 10.4cqi);
		line-height: 0.98;
		letter-spacing: -0.045em;
		font-weight: 650;
		margin: var(--s-5) 0 var(--s-5);
	}
	.accent {
		font-weight: 520;
		letter-spacing: -0.035em;
		padding-right: 0.06em;
	}
	.lead {
		font-size: clamp(1.0625rem, 1rem + 0.4vw, 1.3rem);
		line-height: 1.55;
		color: var(--muted);
		max-width: 33em;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-3);
		margin-top: var(--s-6);
	}
	.tech {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 10px;
		margin: var(--s-5) 0 0;
		color: var(--faint);
		font-size: 0.75rem;
		letter-spacing: 0.08em;
		text-transform: uppercase;
	}
	.tech i {
		width: 5.2px;
		height: 6px;
		clip-path: var(--hex);
		background: var(--brand);
		opacity: 0.7;
	}

	/* The instrument: a glass panel with corner marks, a live clock, and the hive. */
	.hero-visual {
		position: relative;
		margin: 0;
		aspect-ratio: 5 / 4.4;
		border-radius: var(--radius-xl);
		overflow: hidden;
		animation: rise var(--slower) var(--ease) 140ms both;
		background:
			radial-gradient(
				70% 60% at 50% 40%,
				color-mix(in srgb, var(--brand) 7%, transparent),
				transparent 70%
			),
			var(--glass);
	}
	.panel-head {
		position: absolute;
		z-index: 2;
		top: 20px;
		left: 34px;
		right: 34px;
		display: flex;
		justify-content: space-between;
		color: var(--faint);
		font-size: 0.6875rem;
		letter-spacing: 0.12em;
		text-transform: uppercase;
		pointer-events: none;
	}
	.panel-head > span:first-child {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		color: var(--brand-ink);
	}
	.rec {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--bad);
		box-shadow: 0 0 10px var(--bad);
		animation: blink 1.6s steps(2, start) infinite;
	}
	@keyframes blink {
		to {
			opacity: 0.25;
		}
	}
	.tick {
		position: absolute;
		z-index: 2;
		width: 14px;
		height: 14px;
		border: 0 solid color-mix(in srgb, var(--brand) 60%, transparent);
		pointer-events: none;
	}
	.tl {
		top: 10px;
		left: 10px;
		border-top-width: 1.5px;
		border-left-width: 1.5px;
		border-top-left-radius: 6px;
	}
	.tr {
		top: 10px;
		right: 10px;
		border-top-width: 1.5px;
		border-right-width: 1.5px;
		border-top-right-radius: 6px;
	}
	.hive-wrap {
		position: absolute;
		inset: 0;
		mask-image: radial-gradient(90% 85% at 50% 40%, #000 50%, transparent 100%);
	}
	.hero-card {
		position: absolute;
		left: var(--s-4);
		right: var(--s-4);
		bottom: var(--s-4);
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--s-3) var(--s-4);
		padding: var(--s-4) var(--s-5);
		border-radius: var(--radius);
		background: var(--glass-strong);
		border: 1px solid var(--glass-border);
		box-shadow:
			inset 0 1px 0 var(--glass-highlight),
			var(--shadow-sm);
		-webkit-backdrop-filter: blur(16px);
		backdrop-filter: blur(16px);
	}
	.hero-stat {
		display: grid;
		gap: 2px;
		min-width: 0;
		font-size: var(--text-xs);
	}
	.num {
		font-family: var(--font-display);
		font-size: clamp(1.7rem, 1.2rem + 1.5vw, 2.4rem);
		font-weight: 600;
		letter-spacing: -0.045em;
		font-variant-numeric: tabular-nums;
		line-height: 1.05;
		font-variation-settings: 'SHRP' 60;
	}
	.legend {
		grid-column: 1 / -1;
		display: flex;
		flex-wrap: wrap;
		gap: 6px 16px;
		margin: 0;
		padding: var(--s-3) 0 0;
		border-top: 1px solid var(--border);
		list-style: none;
		color: var(--faint);
		font-size: 0.6875rem;
		letter-spacing: 0.04em;
	}
	.legend li {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.k {
		width: 9px;
		height: 10.4px;
		clip-path: var(--hex);
	}
	.k.gpu {
		background: var(--brand);
	}
	.k.cpu {
		background: color-mix(in srgb, var(--brand) 40%, transparent);
	}
	.k.srv {
		background: color-mix(in srgb, var(--muted) 45%, transparent);
	}
	.k.bad {
		background: var(--bad);
	}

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

	/* ================= Sections ================= */
	.section {
		padding-top: var(--s-10);
	}
	.section-head {
		max-width: 680px;
		margin-bottom: var(--s-7);
	}
	.section-head h2,
	.split h2,
	.cta h2,
	.schools h2 {
		font-size: clamp(2rem, 1.2rem + 3vw, 3.4rem);
		letter-spacing: -0.045em;
		line-height: 1.02;
		margin-bottom: var(--s-4);
	}
	.section-head h2 .serif,
	.split h2 .serif {
		color: var(--brand-ink);
		font-weight: 480;
	}
	.section-head p {
		font-size: var(--text-lg);
		line-height: 1.5;
		margin: 0;
	}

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
	.step p,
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
	.more,
	.field-status {
		display: none;
	}
	/* From 761 px the promises are always open: the summary is a plain heading. */
	@media (min-width: 761px) {
		.safety-grid summary {
			pointer-events: none;
		}
	}
	.safety-grid h3,
	.features h3 {
		font-size: var(--text-md);
		letter-spacing: -0.015em;
		margin: 0;
	}
	.safety-grid p,
	.features p {
		margin: 0;
		font-size: var(--text-sm);
		line-height: 1.5;
	}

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
	.more-link {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		margin-top: var(--s-2);
		font-weight: 520;
		text-decoration: none;
	}
	.more-link :global(svg) {
		transition: transform var(--base) var(--ease);
	}
	@media (hover: hover) {
		.more-link:hover :global(svg) {
			transform: translateX(4px);
		}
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

	/* ---- Organisations: a rosette of cells and the list it stands for ---- */
	.org {
		display: grid;
		grid-template-columns: minmax(0, 0.8fr) minmax(0, 1.2fr);
		gap: var(--s-7);
		align-items: center;
	}
	.rosette {
		width: 100%;
		max-width: 420px;
		justify-self: center;
		overflow: visible;
	}
	.rosette path {
		stroke-width: 1.2;
		stroke-linejoin: round;
	}
	.center path {
		fill: var(--surface-2);
		stroke: color-mix(in srgb, var(--brand) 50%, transparent);
	}
	.petal {
		color: var(--muted);
		cursor: default;
		transition: color var(--base) var(--ease);
	}
	.petal path {
		fill: var(--bg-elevated);
		stroke: var(--border-strong);
		transition:
			fill var(--base) var(--ease),
			stroke var(--base) var(--ease),
			transform var(--slow) var(--spring);
		transform-box: fill-box;
		transform-origin: center;
	}
	.petal.on {
		color: var(--on-brand);
	}
	.petal.on path {
		fill: var(--brand);
		stroke: var(--brand-strong);
		transform: scale(1.08);
		filter: drop-shadow(0 0 14px var(--brand-glow));
	}
	.features {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 0 var(--s-5);
	}
	.features li {
		position: relative;
		padding: var(--s-4) 0 var(--s-4) var(--s-4);
		border-top: 1px solid var(--border);
		transition: background-color var(--base) var(--ease);
	}
	.features li::before {
		content: '';
		position: absolute;
		left: 0;
		top: var(--s-4);
		bottom: var(--s-4);
		width: 2px;
		border-radius: 2px;
		background: var(--brand);
		transform: scaleY(0);
		transition: transform var(--base) var(--ease);
	}
	.features li.on::before {
		transform: none;
	}
	.features h3 {
		display: flex;
		align-items: center;
		gap: var(--s-2);
		margin-bottom: 4px;
	}
	.features h3 :global(svg) {
		flex: none;
		color: var(--brand-ink);
	}

	.org-cta {
		display: flex;
		align-items: center;
		gap: var(--s-4);
		flex-wrap: wrap;
		margin-top: var(--s-6);
	}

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

	/* ================= Narrow screens ================= */
	@media (max-width: 1040px) {
		.hero {
			grid-template-columns: 1fr;
			gap: var(--s-6);
			padding-top: var(--s-5);
			min-height: 0;
		}
		.hero-visual {
			aspect-ratio: 4 / 3;
		}
		.split,
		.org,
		.schools {
			grid-template-columns: 1fr;
			gap: var(--s-6);
		}
		.safety-grid {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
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

	/* ================= Phones: „Рояк в джоба“ (docs/design/design-system.md) ================= */
	@media (max-width: 760px) {
		.home {
			padding-top: 0;
		}

		/* The swarm is the screen: the live field first, edge to edge. */
		.hero {
			display: flex;
			flex-direction: column;
			align-items: stretch;
			gap: var(--s-5);
			padding: 0;
		}
		.hero-visual {
			order: -1;
			aspect-ratio: auto;
			height: min(60svh, 500px);
			margin: calc(-1 * var(--s-6)) calc(-1 * var(--gutter)) 0;
			padding-top: 60px;
			border-radius: 0 0 var(--radius-xl) var(--radius-xl);
			border-top: 0;
			border-left: 0;
			border-right: 0;
		}
		.panel-head,
		.tick {
			display: none;
		}
		.hive-wrap {
			mask-image: linear-gradient(transparent 4%, #000 22%, #000 70%, transparent 100%);
		}
		.copy-status {
			display: none;
		}
		.field-status {
			display: inline-flex;
			position: absolute;
			top: 74px;
			left: var(--gutter);
			background: var(--glass-strong);
			border: 1px solid var(--glass-border);
			-webkit-backdrop-filter: blur(12px);
			backdrop-filter: blur(12px);
		}
		.hero-card {
			left: var(--gutter);
			right: var(--gutter);
			bottom: var(--s-4);
			padding: var(--s-4);
			gap: var(--s-3);
		}
		.legend {
			display: none;
		}
		/* Two numbers side by side on a narrow phone: "167,5 хил." must fit half the card. */
		.num {
			font-size: min(2.5rem, 7vw);
		}
		.display {
			font-size: min(2.3rem, 10.4cqi);
			margin: var(--s-2) 0 var(--s-3);
		}
		.lead {
			font-size: var(--text-md);
			margin: 0;
		}
		.tech {
			display: none;
		}
		.actions {
			margin-top: var(--s-5);
			display: grid;
			gap: var(--s-2);
		}
		.actions .button {
			width: 100%;
		}
		.actions .secondary {
			background: transparent;
			border-color: transparent;
			box-shadow: none;
			color: var(--brand-ink);
		}

		/* Rails: swipe sideways, the next card peeking; the page itself never scrolls
		   sideways. */
		.proof,
		.steps,
		.uses {
			display: flex;
			gap: var(--s-3);
			margin: 0 calc(-1 * var(--gutter));
			padding: 0 var(--gutter);
			overflow-x: auto;
			overscroll-behavior-x: contain;
			scroll-snap-type: x mandatory;
			scroll-padding-inline: var(--gutter);
			scrollbar-width: none;
		}
		.proof::-webkit-scrollbar,
		.steps::-webkit-scrollbar,
		.uses::-webkit-scrollbar {
			display: none;
		}
		.proof > *,
		.steps > *,
		.uses > * {
			flex: 0 0 auto;
			scroll-snap-align: start;
		}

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

		.section {
			padding-top: var(--s-7);
		}
		.section-head {
			margin-bottom: var(--s-4);
		}
		.section-head h2,
		.split h2,
		.cta h2,
		.schools h2 {
			font-size: 1.85rem;
			margin-bottom: var(--s-2);
		}
		.section-head p,
		.split p {
			font-size: var(--text-md);
		}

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
		.uses .use {
			width: 82%;
		}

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

		.split {
			gap: var(--s-4);
		}
		.verdict-row {
			grid-template-columns: auto 1fr;
		}
		.hash {
			display: none;
		}

		.rosette {
			max-width: 260px;
		}
		/* What an organisation gets: an inset grouped list. */
		.features {
			display: block;
			background: var(--bg-elevated);
			border: 1px solid var(--border);
			border-radius: var(--radius-lg);
		}
		.features li {
			padding: var(--s-4) var(--s-5);
		}
		.features li:first-child {
			border-top: 0;
		}
		.features li::before {
			display: none;
		}
		.org-cta .button {
			width: 100%;
		}

		.schools {
			padding: var(--s-5);
			gap: var(--s-5);
		}
		.cta {
			padding: var(--s-7) 0 var(--s-4);
		}
		.cta .button {
			width: 100%;
		}

		/* The footer's links, as a native list. */
		.more {
			display: block;
			padding-top: var(--s-7);
		}
		.more h2 {
			font-family: var(--font-mono);
			font-size: 0.75rem;
			font-weight: 500;
			letter-spacing: 0.12em;
			text-transform: uppercase;
			color: var(--faint);
			margin: 0 0 var(--s-2) var(--s-4);
		}
		.rows {
			list-style: none;
			margin: 0;
			padding: 0;
			background: var(--bg-elevated);
			border: 1px solid var(--border);
			border-radius: var(--radius-lg);
			overflow: hidden;
		}
		.rows li + li {
			border-top: 1px solid var(--border);
		}
		.rows a {
			display: flex;
			align-items: center;
			gap: var(--s-3);
			min-height: 54px;
			padding: 0 var(--s-4);
			color: var(--text);
			text-decoration: none;
			-webkit-tap-highlight-color: transparent;
			transition: background-color var(--fast) var(--ease);
		}
		.rows a:active {
			background: var(--fill);
		}
		.rows a > :global(svg:first-child) {
			color: var(--brand-ink);
		}
		.rows a > :global(svg:last-child) {
			color: var(--faint);
		}
		.rows span {
			flex: 1;
		}
		.fine {
			margin: var(--s-4) var(--s-4) 0;
			font-size: var(--text-xs);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.hero-copy > *,
		.hero-visual {
			animation: none;
		}
		:global(.js) .verdict .verdict-row {
			opacity: 1;
			transform: none;
		}
	}
</style>
