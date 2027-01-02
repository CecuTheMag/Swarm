<script lang="ts">
	import { onDestroy, onMount, untrack } from 'svelte';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { WorkerSession, type SessionStatus } from '#lib/worker/session.svelte.ts';
	import { ScreenAwake } from '#lib/worker/wake-lock.svelte.ts';
	import { DeviceConditions } from '#lib/worker/conditions.svelte.ts';
	import {
		LOW_BATTERY,
		POWER_LEVELS,
		loadPower,
		pauseReason,
		savePower,
		type PauseReason,
		type Power
	} from '#lib/worker/pacing.ts';
	import { loadCommunity, saveCommunity } from '#lib/worker/consent.ts';
	import { wsUrl } from '#lib/net.ts';
	import { deviceDetail } from '#lib/device-name.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import NetworkCard from '#lib/worker/NetworkCard.svelte';
	import type { Backend } from '#lib/protocol/Backend.ts';
	import type { DeviceControl } from '#lib/protocol/DeviceControl.ts';
	import type { ProgramSummary } from '#lib/protocol/ProgramSummary.ts';

	// The page a device joins from (spec 0010): `joinCode` names the network of the link;
	// without one the device joins the public network.
	let { joinCode }: { joinCode?: string } = $props();

	// `?backend=wasm` computes on the CPU even when there is a GPU (for comparisons).
	const session = new WorkerSession(
		wsUrl('/ws/worker'),
		page.url.searchParams.get('backend') === 'wasm' ? 'wasm' : undefined,
		// Fixed for the page's life: a new link is a new page.
		untrack(() => joinCode)
	);
	const awake = new ScreenAwake();
	const conditions = new DeviceConditions();
	session.power = loadPower();
	onDestroy(() => {
		session.destroy();
		awake.destroy();
		conditions.destroy();
	});

	function choosePower(power: Power) {
		session.power = power;
		savePower(power);
	}

	// Reviewed programs of other networks (spec 0012): the contributor's choice.
	let community = $state(loadCommunity());
	session.community = untrack(() => community);
	function chooseCommunity(allowed: boolean) {
		community = allowed;
		session.community = allowed;
		saveCommunity(allowed);
	}
	let approved = $state<ProgramSummary[]>([]);
	onMount(async () => {
		const res = await fetch('/api/programs/approved').catch(() => null);
		if (res?.ok) approved = (await res.json()) as ProgramSummary[];
	});

	// `?background` keeps computing while the page is hidden: the presenting laptop's
	// worker tab behind the projector, later lab PCs. The battery still pauses.
	const background = page.url.searchParams.has('background');

	// Hidden page or low battery: pause; back to normal: resume (spec 0007).
	$effect(() => {
		session.setPause(pauseReason(conditions.hidden && !background, conditions.battery));
	});

	// ---- The reactor: honey rises one tenth per computed part; ten seal a cell. ----
	const PER_CELL = 10;
	const fill = $derived((session.unitsAccepted % PER_CELL) / PER_CELL);
	const sealed = $derived(Math.floor(session.unitsAccepted / PER_CELL));
	let reactor: HTMLDivElement | undefined = $state();
	let lastUnits = 0;
	let lastWave = 0;
	let burst = $state(0);
	// Finished parts send a wave of honey through the page's comb from the reactor: at most
	// one every 2.5 s, or 0.8 s when a cell is sealed, so a fast device computing a part every
	// few milliseconds does not keep the whole page repainting.
	$effect(() => {
		const n = session.unitsAccepted;
		const sealedNow = Math.floor(n / PER_CELL) > Math.floor(lastUnits / PER_CELL);
		const now = performance.now();
		if (n > lastUnits && reactor && now - lastWave > (sealedNow ? 800 : 2500)) {
			lastWave = now;
			const r = reactor.getBoundingClientRect();
			dispatchEvent(
				new CustomEvent('swarm:pulse', {
					detail: { x: r.left + r.width / 2, y: r.top + r.height / 2, strong: sealedNow }
				})
			);
			burst++;
		}
		lastUnits = n;
	});

	const backendText: Record<Backend, string> = {
		webgpu: 'Видеокарта',
		wasm: 'Процесор',
		native: 'Сървър'
	};

	// What is happening, said plainly: a headline and one line of explanation.
	const statusText: Record<SessionStatus, { title: string; detail: string }> = {
		stopped: {
			title: 'Готово за включване',
			detail: 'Натиснете бутона и устройството ще започне да помага.'
		},
		starting: { title: 'Подготовка…', detail: 'Проверяваме какво може това устройство.' },
		connecting: { title: 'Свързване…', detail: 'Само секунда.' },
		computing: {
			title: 'Помагате в момента',
			detail: 'Устройството изчислява част от обща задача. Можете да спрете по всяко време.'
		},
		waiting: {
			title: 'Включено',
			detail: 'В момента няма работа. Ще започнем, щом се появи нова задача.'
		},
		reconnecting: {
			title: 'Връзката прекъсна',
			detail: 'Свързваме се отново автоматично. Не е нужно да правите нищо.'
		},
		recovering: {
			title: 'Графичният процесор спря да отговаря',
			detail: 'Ще опитаме отново автоматично. Не е нужно да правите нищо.'
		},
		paused: { title: 'На пауза', detail: 'Ще продължим сами, щом е възможно.' },
		held: { title: 'Включено, не изчислява', detail: 'Мрежата не дава работа в момента.' },
		unsupported: {
			title: 'Този браузър не може да помага',
			detail: 'Нужен е по-нов браузър.'
		}
	};

	const pauseText: Record<PauseReason, string> = {
		hidden: 'Страницата е скрита. Изчисленията продължават, щом се върнете.',
		battery: `Батерията е под ${LOW_BATTERY * 100} %. Изчисленията продължават при зареждане.`
	};

	/** The owner's decision, said plainly (spec 0010). */
	function controlText(control: DeviceControl): string | null {
		switch (control.state) {
			case 'running':
				return null;
			case 'paused_by_owner':
				return 'Собственикът на мрежата спря това устройство на пауза.';
			case 'network_paused':
				return 'Мрежата е на пауза. Продължава автоматично, щом собственикът я пусне.';
			case 'outside_hours':
				return control.resumes_at
					? `Извън работното време на мрежата. Продължава автоматично ${new Date(
							control.resumes_at
						).toLocaleString('bg-BG', {
							weekday: 'long',
							hour: '2-digit',
							minute: '2-digit'
						})}.`
					: 'Извън работното време на мрежата.';
			case 'pending_approval':
				return 'Чака одобрение от администратор на мрежата. Ще започне веднага след това.';
			case 'removed':
				return 'Устройството е премахнато от мрежата.';
		}
	}

	const powerText: Record<Power, string> = {
		25: 'Леко',
		50: 'Умерено',
		75: 'Препоръчано',
		100: 'Максимум'
	};

	const active = $derived(!['stopped', 'unsupported'].includes(session.status));
	const ownerNotice = $derived(active ? controlText(session.control) : null);
	// When the queue runs dry the coordinator says to ask again in 2 s, so even a short
	// gap between jobs reads "waiting" for at least that long. The page keeps saying it
	// is computing for 3 s: a gap the next request fills never shows, an empty queue does.
	const HOLD_MS = 3000;
	let shown = $state<SessionStatus>(untrack(() => session.status));
	$effect(() => {
		const now = session.status;
		if (now === 'waiting' && untrack(() => shown) === 'computing') {
			const hold = setTimeout(() => (shown = 'waiting'), HOLD_MS);
			return () => clearTimeout(hold);
		}
		shown = now;
	});
	const busy = $derived(shown === 'computing');
	const mb = (bytes: number) => Math.round(bytes / 1e6);
	const status = $derived.by(() => {
		const loading = session.loading;
		if (!busy || !loading) return statusText[shown];
		if (loading === 'preparing')
			return {
				title: 'Подготвя модела…',
				detail: 'Първата част от такава задача отнема повече време. Следващите са бързи.'
			};
		return {
			title: 'Изтегля модела…',
			detail: `${mb(loading.loaded)} от ${mb(loading.total)} MB. Прави се веднъж, после моделът остава на устройството.`
		};
	});
	// A phone's screen stays on while it computes; a paused one may sleep.
	$effect(() => {
		void awake.set(active && session.status !== 'paused');
	});
</script>

<main class="worker">
	<section class="console card" class:active class:busy aria-labelledby="status-title">
		<div class="reactor" bind:this={reactor} style:--fill={fill}>
			<!-- The cell's track, and six bees orbiting it while the device works. The orbit is
			     its own layer and turns as a whole, so the compositor does it and a device that
			     is computing spends no main-thread time on it. -->
			<svg class="track" viewBox="0 0 120 120" aria-hidden="true">
				<path d="M60 4l48.5 28v56L60 116 11.5 88V32z" />
				<path class="inner" d="M60 14l39.8 23v46L60 106 20.2 83V37z" />
			</svg>
			<svg class="orbit turn" viewBox="0 0 120 120" aria-hidden="true">
				{#each [0, 1, 2, 3, 4, 5] as k (k)}
					<path
						class="bee"
						style:--k={k}
						transform="rotate({k * 60} 60 60)"
						d="M60 -1.5l4.3 2.5v5L60 8.5 55.7 6V1z"
					/>
				{/each}
			</svg>
			{#key burst}<span class="burst" aria-hidden="true"></span>{/key}
			{#if active}
				<button class="power-btn stop" onclick={() => session.stop()}>
					<span class="honey" aria-hidden="true"></span>
					<Icon name="pause" size={30} />
					<span>Спри</span>
				</button>
			{:else}
				<button
					class="power-btn start"
					onclick={() => session.start()}
					disabled={session.status === 'unsupported'}
				>
					<Icon name="power" size={30} />
					<span>Включи се</span>
				</button>
			{/if}
		</div>

		<div class="state" aria-live="polite">
			<h1 id="status-title">
				<span data-testid="status" data-status={session.status}>{status.title}</span>
			</h1>
			<p class="muted">{status.detail}</p>
			{#if active && awake.held}
				<span class="badge" data-testid="screen-awake">
					<Icon name="phone" size={14} /> Екранът остава включен
				</span>
			{/if}
		</div>

		{#if active && session.pausedFor}
			<p class="notice warn" role="status" data-testid="paused" data-reason={session.pausedFor}>
				<Icon name={session.pausedFor === 'battery' ? 'battery' : 'eye'} size={18} />
				{pauseText[session.pausedFor]}
			</p>
		{/if}

		{#if ownerNotice}
			<p
				class="notice"
				class:warn={session.control.state !== 'removed'}
				class:bad={session.control.state === 'removed'}
				role="status"
				data-testid="owner-notice"
				data-control={session.control.state}
			>
				<Icon name={session.control.state === 'outside_hours' ? 'info' : 'pause'} size={18} />
				{ownerNotice}
			</p>
		{/if}

		{#if session.unfitForAi}
			<p class="notice warn" role="status" data-testid="unfit-ai">
				<Icon name="info" size={18} />
				Графичният процесор на това устройство не се справя с езиковия модел, затова то не получава въпроси
				към модела. Другите задачи продължават.
			</p>
		{/if}

		{#if session.status === 'unsupported'}
			<p class="notice bad" role="alert">
				<Icon name="alert" size={18} />
				<span>
					Обновете браузъра или отворете страницата в Chrome, Edge или Safari.
					{#if session.error}<span class="muted err">{session.error}</span>{/if}
				</span>
			</p>
		{:else if session.error}
			<p class="notice bad" role="alert"><Icon name="alert" size={18} /> {session.error}</p>
		{/if}
	</section>

	<section class="card power-card" aria-labelledby="power-label">
		<div class="power-head">
			<h2 id="power-label">Мощност</h2>
			<span class="muted">{powerText[session.power as Power] ?? `${session.power} %`}</span>
		</div>
		<div class="segmented power" role="group" aria-labelledby="power-label">
			{#each POWER_LEVELS as level (level)}
				<button
					aria-pressed={session.power === level}
					data-testid="power-{level}"
					disabled={level > session.maxPower}
					onclick={() => choosePower(level)}
				>
					{level} %
				</button>
			{/each}
		</div>
		{#if session.maxPower < 100}
			<p class="muted hint" data-testid="power-limit">
				Мрежата позволява до {session.maxPower} %: устройството ползва {session.effectivePower} %.
			</p>
		{/if}
		<p class="muted hint">
			{session.power === 100
				? 'Устройството изчислява без почивка. Подходящо за компютър на зарядно.'
				: `Устройството изчислява ${session.power} % от времето и почива останалото, за да не се нагрява.`}
			{background ? 'Продължава и когато страницата е скрита.' : ''}
		</p>
	</section>

	<section class="card consent-card" aria-labelledby="consent-label">
		<label class="consent">
			<input
				type="checkbox"
				class="switch"
				checked={community}
				disabled={active}
				data-testid="community"
				onchange={(e) => chooseCommunity(e.currentTarget.checked)}
			/>
			<span>
				<strong id="consent-label">Програми от общността</strong>
				<span class="muted">
					Изчислявайте и програми на други хора, одобрени след преглед{active
						? '. Спрете, за да промените'
						: ''}. Никоя програма няма достъп до нищо извън паметта си: нито до мрежата, нито до
					файловете ви. Програмите на мрежата, в която сте се включили, се изпълняват винаги.
				</span>
			</span>
		</label>
		{#if approved.length > 0}
			<details class="approved">
				<summary>Одобрени програми ({approved.length})</summary>
				<ul>
					{#each approved as p (p.id)}
						<li>
							<strong>{p.name}</strong> · {p.network_name}{p.description
								? ` — ${p.description}`
								: ''}
							{#if p.source_url}
								<a href={p.source_url} rel="external noopener noreferrer">код</a>
							{/if}
						</li>
					{/each}
				</ul>
			</details>
		{/if}
	</section>

	<NetworkCard code={joinCode ?? 'public'} mine={session.unitsAccepted} />
	{#if !joinCode}
		<p class="muted hint other">
			Имате код от училище или организация? <a href={resolve('/join')}>
				Включете се в нейната мрежа
			</a>.
		</p>
	{/if}

	<!-- A phone has no app to install. -->
	<p class="muted hint other for-computers">
		Да помага и без отворена страница?
		<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a query is added -->
		<a href={`${resolve('/download')}${joinCode ? `?code=${joinCode}` : ''}`}>
			Инсталирайте приложението
		</a>.
	</p>

	<section class="stats" aria-label="Вашият принос">
		<div class="card stat">
			<div class="value" data-testid="accepted">{session.unitsAccepted}</div>
			<div class="label">
				изчислени части{session.unitsRejected > 0 ? ` · ${session.unitsRejected} отхвърлени` : ''}
			</div>
		</div>
		<div class="card stat">
			<div class="value">{session.lastUnitMs === null ? '—' : `${session.lastUnitMs} ms`}</div>
			<div class="label">за последната част</div>
		</div>
		<div class="card stat">
			<div class="value device" data-testid="device" data-backend={session.device?.backend}>
				{session.device ? backendText[session.device.backend] : '—'}
			</div>
			<div class="label">
				{session.device ? deviceDetail(session.device) : 'с какво смята'}
			</div>
		</div>
	</section>

	{#if session.unitsAccepted > 0}
		<section class="comb-tally card" aria-label="Запечатани клетки">
			<div class="tally-head">
				<span class="eyebrow">Вашата пита</span>
				<span class="muted mono tnum">{sealed} × {PER_CELL} части</span>
			</div>
			<div class="cells" aria-hidden="true">
				{#each Array.from({ length: Math.min(sealed, 48) }, (_, i) => i) as i (i)}
					<span class="sealed" style:--i={i}></span>
				{/each}
				{#if sealed > 48}<span class="more mono tnum">+{sealed - 48}</span>{/if}
				<span class="filling" style:--fill={fill}></span>
			</div>
			<p class="muted hint">
				Всяка клетка се запечатва от {PER_CELL} изчислени части, приети от мрежата.
			</p>
		</section>
	{/if}

	<ul class="promises">
		<li><Icon name="lock" size={18} /> Без лични данни и без профил</li>
		<li><Icon name="eye" size={18} /> Спира, когато превключите на друго</li>
		<li><Icon name="shield" size={18} /> Само проверени изчисления</li>
		<li>
			<Icon name="info" size={18} />
			<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a #section is added -->
			<a href={resolve('/') + '#safety'}>Как пазим устройството ви</a>
			· <a href={resolve('/privacy')}>Какво пазим за вас</a>
		</li>
	</ul>
</main>

<style>
	.worker {
		max-width: 760px;
		display: grid;
		gap: var(--s-4);
		padding-top: var(--s-6);
	}

	/* ---------- Community programs ---------- */
	.consent {
		display: flex;
		gap: var(--s-3);
		align-items: flex-start;
		cursor: pointer;
	}
	.consent input {
		width: 20px;
		height: 20px;
		margin-top: 3px;
		flex: none;
	}
	.consent > span {
		display: grid;
		gap: 4px;
		font-size: var(--text-sm);
		line-height: 1.5;
	}
	.consent strong {
		color: var(--text);
		font-size: var(--text-md);
	}
	.approved {
		margin-top: var(--s-3);
	}
	.approved summary {
		cursor: pointer;
		color: var(--muted);
	}
	.approved ul {
		margin: var(--s-2) 0 0;
		padding-left: var(--s-5);
		display: grid;
		gap: 4px;
	}

	/* ---------- The console: the reactor cell and the status ---------- */
	.console {
		position: relative;
		overflow: hidden;
		display: grid;
		justify-items: center;
		gap: var(--s-5);
		text-align: center;
		padding: clamp(var(--s-6), 6vw, var(--s-8)) var(--s-5);
		border-radius: var(--radius-xl);
		background:
			radial-gradient(
				60% 50% at 50% 30%,
				color-mix(in srgb, var(--brand) 9%, transparent),
				transparent 70%
			),
			var(--bg-elevated);
	}
	/* Working: the light under the cell breathes. */
	.console.active::before {
		content: '';
		position: absolute;
		inset: 0;
		background: radial-gradient(
			40% 36% at 50% 30%,
			color-mix(in srgb, var(--brand) 16%, transparent),
			transparent 70%
		);
		animation: breathe 3.2s var(--ease-in-out) infinite alternate;
		pointer-events: none;
	}
	@keyframes breathe {
		from {
			opacity: 0.4;
		}
	}
	.reactor {
		position: relative;
		width: clamp(220px, 56vw, 270px);
		aspect-ratio: 1;
		display: grid;
		place-items: center;
	}
	.reactor > svg {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		overflow: visible;
	}
	.track path {
		fill: none;
		stroke: var(--border-strong);
		stroke-width: 1;
		stroke-linejoin: round;
	}
	.track .inner {
		stroke: color-mix(in srgb, var(--brand) 22%, transparent);
		stroke-dasharray: 2 4;
	}
	.active .track path:first-child {
		stroke: color-mix(in srgb, var(--brand) 45%, transparent);
	}
	.bee {
		fill: var(--brand);
		filter: drop-shadow(0 0 4px var(--brand-glow));
	}
	.turn {
		opacity: 0;
		transition:
			opacity var(--base) var(--ease),
			scale var(--slow) var(--spring);
		scale: 0.92;
	}
	.active .turn {
		opacity: 0.55;
		scale: 1;
		will-change: transform;
		/* One speed: changing a running animation's duration would jump the angle. Busy
		   and waiting differ by brightness. */
		animation: spin 9s linear infinite;
	}
	.busy .turn {
		opacity: 1;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	/* A finished part: a ring of honey leaves the cell. */
	.burst {
		position: absolute;
		inset: 0;
		margin: auto;
		height: 72%;
		width: 62.35%;
		clip-path: var(--hex);
		background: radial-gradient(
			closest-side,
			transparent 70%,
			color-mix(in srgb, var(--brand) 55%, transparent)
		);
		opacity: 0;
		pointer-events: none;
		animation: burst 900ms var(--ease) both;
	}
	@keyframes burst {
		from {
			opacity: 1;
			transform: scale(0.9);
		}
		to {
			opacity: 0;
			transform: scale(1.35);
		}
	}

	/* A regular hexagon (width = 0.866 × height), centred inside the dashed outline
	   (which is 92 of the 120 units tall): the edges stay parallel all the way out. */
	.power-btn {
		position: relative;
		height: 72%;
		width: 62.35%;
		padding: 0;
		border: 0;
		border-radius: 0;
		clip-path: polygon(50% 0, 100% 25%, 100% 75%, 50% 100%, 0 75%, 0 25%);
		flex-direction: column;
		gap: 6px;
		font-size: var(--text-lg);
		font-weight: 620;
		letter-spacing: -0.02em;
		white-space: normal;
		box-shadow: none;
		transition:
			transform var(--slow) var(--spring),
			background-color var(--base) var(--ease),
			filter var(--base) var(--ease);
	}
	.power-btn > :global(*) {
		position: relative;
	}
	/* Ready: a full cell of honey, lit from above, slowly glowing. */
	.power-btn.start {
		background:
			radial-gradient(90% 70% at 40% 15%, rgb(255 244 210 / 0.75), transparent 55%),
			linear-gradient(170deg, var(--brand-strong), var(--brand) 45%, var(--brand-deep));
		filter: drop-shadow(0 18px 30px var(--brand-glow));
		animation: glow 3s var(--ease-in-out) infinite alternate;
	}
	@keyframes glow {
		to {
			filter: drop-shadow(0 18px 44px var(--brand-glow)) brightness(1.06);
		}
	}
	@media (hover: hover) {
		.power-btn.start:hover {
			transform: scale(1.04) rotate(-2deg);
		}
		.power-btn.stop:hover {
			color: var(--bad);
		}
	}
	.power-btn:active,
	.power-btn.start:active {
		transform: scale(0.95);
		transition-duration: var(--press);
	}
	/* Working: a dark cell that fills with honey, a tenth per computed part. */
	.power-btn.stop {
		background: var(--surface-2);
		color: var(--text);
		overflow: hidden;
	}
	.honey {
		position: absolute !important;
		inset: 0;
		background: linear-gradient(
			180deg,
			color-mix(in srgb, var(--brand-strong) 80%, transparent),
			var(--brand-deep)
		);
		transform-origin: bottom;
		transform: scaleY(calc(0.06 + var(--fill) * 0.94));
		transition: transform var(--slower) var(--spring);
		opacity: 0.55;
	}
	/* The surface of the honey: a gentle wave. */
	.honey::before {
		content: '';
		position: absolute;
		left: -50%;
		right: -50%;
		top: -6px;
		height: 12px;
		background: radial-gradient(12px 6px at 12px 6px, var(--brand-strong) 98%, transparent) 0 0 /
			24px 12px repeat-x;
		animation: wave 2.4s linear infinite;
	}
	@keyframes wave {
		to {
			transform: translateX(24px);
		}
	}
	.power-btn:disabled {
		animation: none;
		filter: grayscale(0.6);
	}

	.state {
		display: grid;
		justify-items: center;
		gap: var(--s-2);
		max-width: 46ch;
	}
	.state h1 {
		font-size: clamp(1.6rem, 1.2rem + 1.6vw, 2.25rem);
		letter-spacing: -0.03em;
		margin: 0;
	}
	/* Room for the longest status line, so the card does not grow when the device starts. */
	.state p {
		margin: 0;
		font-size: var(--text-md);
		min-height: 2lh;
	}
	@media (max-width: 480px) {
		.state p {
			min-height: 3lh;
		}
	}
	.notice {
		text-align: left;
		width: 100%;
		margin: 0;
	}
	.err {
		display: block;
		font-size: var(--text-xs);
		margin-top: 4px;
		overflow-wrap: anywhere;
	}

	/* ---------- Power ---------- */
	.power-card {
		display: grid;
		gap: var(--s-3);
	}
	.power-head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--s-3);
	}
	.power-head h2 {
		font-size: var(--text-lg);
		margin: 0;
	}
	.power {
		width: 100%;
	}
	.hint {
		margin: 0;
		font-size: var(--text-sm);
	}
	.other {
		text-align: center;
	}

	/* ---------- Stats ---------- */
	.stats {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: var(--s-4);
	}
	.stats .card {
		padding: var(--s-4) var(--s-5);
		min-width: 0;
	}
	.device {
		overflow-wrap: anywhere;
	}
	.stats .label {
		overflow-wrap: anywhere;
	}

	.stats .card {
		position: relative;
		overflow: hidden;
	}
	.stats .card::after {
		content: '';
		position: absolute;
		right: -14px;
		bottom: -18px;
		width: 64px;
		height: 74px;
		clip-path: var(--hex);
		background: var(--brand-soft);
	}
	.stats .label {
		font-family: var(--font-mono);
		font-size: 0.6875rem;
		letter-spacing: 0.06em;
		text-transform: uppercase;
	}

	/* ---------- The sealed cells ---------- */
	.comb-tally {
		display: grid;
		gap: var(--s-3);
	}
	.tally-head {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: var(--s-3);
	}
	.tally-head .eyebrow {
		margin: 0;
	}
	.tally-head .mono {
		font-size: var(--text-xs);
	}
	.cells {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
	}
	.sealed,
	.filling {
		width: 22px;
		height: 25.4px;
		clip-path: var(--hex);
	}
	.sealed {
		background: linear-gradient(170deg, var(--brand-strong), var(--brand-deep));
		animation: seal 700ms var(--spring) both;
	}
	@keyframes seal {
		from {
			transform: scale(0.2) rotate(-60deg);
			opacity: 0;
		}
	}
	.more {
		align-self: center;
		padding: 0 6px;
		font-size: var(--text-xs);
		color: var(--brand-ink);
	}
	.filling {
		background: linear-gradient(
			to top,
			var(--brand) calc(var(--fill) * 100%),
			var(--fill-strong) 0
		);
	}

	.promises {
		list-style: none;
		margin: var(--s-3) 0 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: var(--s-3) var(--s-5);
		color: var(--muted);
		font-size: var(--text-sm);
	}
	.promises li {
		display: flex;
		align-items: center;
		gap: var(--s-2);
	}
	.promises :global(svg) {
		flex: none;
		color: var(--brand-ink);
	}

	/* ---------- Phones: the app's main screen (docs/design/design-system.md) ---------- */
	@media (max-width: 760px) {
		.worker {
			padding-top: var(--s-3);
			gap: var(--s-3);
		}
		/* The control is the screen: no card around it. */
		.console {
			background: transparent;
			border: 0;
			box-shadow: none;
			padding: var(--s-5) 0 var(--s-4);
			gap: var(--s-4);
		}
		.console {
			overflow: visible;
		}
		.reactor {
			width: min(72vw, 290px);
		}
		.power-btn {
			font-size: 1.375rem;
		}
		.state h1 {
			font-size: 1.75rem;
		}

		/* The figures: one widget, hairlines between, not three boxes. */
		.stats {
			grid-template-columns: 1fr 1fr;
			gap: 0;
			background: var(--bg-elevated);
			border: 1px solid var(--border);
			border-radius: var(--radius-lg);
			box-shadow: var(--shadow-sm);
			overflow: hidden;
		}
		.stats .card {
			background: none;
			border: 0;
			border-radius: 0;
			box-shadow: none;
			padding: var(--s-4);
		}
		.stats .card:first-child {
			border-right: 1px solid var(--border);
		}
		.stats .card:last-child {
			grid-column: 1 / -1;
			border-top: 1px solid var(--border);
		}
		.stats :global(.value) {
			font-size: 1.5rem;
		}

		/* Community programs: a settings row with a switch on the right. */
		.consent {
			justify-content: space-between;
		}
		.consent .switch {
			order: 2;
			appearance: none;
			-webkit-appearance: none;
			width: 51px;
			height: 31px;
			margin: 0;
			border: 0;
			border-radius: var(--pill);
			background:
				radial-gradient(circle at 15.5px 50%, #fff 12.5px, transparent 13.5px) no-repeat,
				rgb(118 118 128 / 0.24);
			background-position:
				0 0,
				0 0;
			cursor: pointer;
			transition:
				background-color var(--base) var(--ease),
				background-position var(--base) var(--ease);
			box-shadow: none;
		}
		/* A switch, not a box: no tick. */
		.consent .switch::before {
			display: none;
		}
		.consent .switch:checked {
			background:
				radial-gradient(circle at 15.5px 50%, #fff 12.5px, transparent 13.5px) no-repeat,
				var(--brand-strong);
			background-position:
				20px 0,
				0 0;
			box-shadow: none;
		}
		.consent .switch:disabled {
			opacity: 0.5;
		}

		.other {
			padding: var(--s-2) 0;
		}

		/* On a phone your own figures come before the settings. */
		.power-card {
			order: 1;
		}
		.stats {
			order: 2;
		}
		.comb-tally {
			order: 2;
		}
		.worker > :global(.network) {
			order: 3;
		}
		.other {
			order: 4;
		}
		.consent-card {
			order: 5;
		}
		.promises {
			order: 6;
		}

		/* The promises: a grouped list. */
		.promises {
			grid-template-columns: 1fr;
			gap: 0;
			margin-top: var(--s-2);
			background: var(--bg-elevated);
			border: 1px solid var(--border);
			border-radius: var(--radius-lg);
			overflow: hidden;
			color: var(--text);
		}
		.promises li {
			min-height: 52px;
			padding: 0 var(--s-4);
			gap: var(--s-3);
		}
		.promises li + li {
			border-top: 1px solid var(--border);
		}
	}
	@media (pointer: coarse) {
		.for-computers {
			display: none;
		}
	}
</style>
