<script lang="ts">
	import Icon from '$web/lib/ui/Icon.svelte';
	import Switch from '../lib/ui/Switch.svelte';
	import NetworkPicker from '../lib/ui/NetworkPicker.svelte';
	import Offline from './Offline.svelte';
	import { agent } from '../lib/agent.svelte';
	import { type Options, changed, parseArgs, toArgs } from '../lib/view';

	const current = $derived(agent.status ? parseArgs(agent.status.setup.args) : null);
	// A working copy: what the form shows until it is applied or thrown away.
	let draft = $state<Options | null>(null);
	let networkReady = $state(true);
	let saved = $state(false);

	$effect(() => {
		if (current && !draft) draft = structuredClone($state.snapshot(current));
	});

	const dirty = $derived(!!(draft && current && changed(draft, current)));

	async function apply() {
		if (!draft) return;
		// The power set from the overview counts as the starting power from now on.
		const opts = { ...draft, power: agent.status?.power ?? draft.power };
		if (await agent.install(toArgs(opts), 'Прилага настройките…')) {
			draft = null;
			saved = true;
			setTimeout(() => (saved = false), 3000);
		}
	}

	const IDLE = [1, 2, 5, 10, 15, 30];
	const BATTERY = [0, 10, 20, 30, 40, 50, 60, 80];
</script>

<header class="head">
	<h1>Настройки</h1>
	<p class="muted">Кога и колко дава компютърът. Паузата и мощността са в Преглед.</p>
</header>

{#if agent.offline && !agent.status}
	<Offline />
{:else if draft}
	<div class="groups">
		<section aria-labelledby="g-net">
			<h2 id="g-net">Мрежа</h2>
			<div class="row stack">
				<div class="text">
					<b>За коя мрежа изчислява</b>
					<span class="muted small">Смяната на мрежата прекъсва частите, които се изчисляват.</span>
				</div>
				<NetworkPicker url={draft.url} bind:code={draft.join} bind:ready={networkReady} />
			</div>
		</section>

		<section aria-labelledby="g-when">
			<h2 id="g-when">Кога изчислява</h2>
			<div class="row">
				<div class="text">
					<b>Кога</b>
					<span class="muted small">
						{draft.when === 'idle'
							? 'Само докато никой не ползва компютъра. Спира веднага щом го докоснете.'
							: 'През цялото време, докато компютърът е включен. За кабинет или сървър.'}
					</span>
				</div>
				<div class="segmented" role="radiogroup" aria-label="Кога">
					<button
						role="radio"
						aria-checked={draft.when === 'idle'}
						onclick={() => (draft!.when = 'idle')}>Когато е свободен</button
					>
					<button
						role="radio"
						aria-checked={draft.when === 'always'}
						onclick={() => (draft!.when = 'always')}>Винаги</button
					>
				</div>
			</div>
			{#if draft.when === 'idle'}
				<div class="row">
					<div class="text">
						<b>Свободен след</b>
						<span class="muted small">Минути без клавиатура и мишка, преди да започне.</span>
					</div>
					<select bind:value={draft.idleMinutes} aria-label="Минути">
						{#each IDLE as m (m)}<option value={m}>{m} мин.</option>{/each}
					</select>
				</div>
			{/if}
			<div class="row">
				<div class="text">
					<b>На батерия</b>
					<span class="muted small">Спира, когато зарядът падне под прага.</span>
				</div>
				<select bind:value={draft.batteryMin} aria-label="Праг на батерията">
					{#each BATTERY as b (b)}<option value={b}
							>{b ? `под ${b} %` : 'никога не спира'}</option
						>{/each}
				</select>
			</div>
			<div class="row">
				<div class="text">
					<b>При мобилни данни</b>
					<span class="muted small"
						>Изчислява и когато връзката е с ограничен трафик, например споделена от телефон.</span
					>
				</div>
				<Switch bind:checked={draft.ignoreMetered} label="При мобилни данни" />
			</div>
			<div class="row">
				<div class="text">
					<b>При включен екран</b>
					<span class="muted small"
						>Изчислява и когато програма държи екрана: за компютър, който нарочно не заспива.</span
					>
				</div>
				<Switch bind:checked={draft.ignoreScreen} label="При включен екран" />
			</div>
		</section>

		<section aria-labelledby="g-hw">
			<h2 id="g-hw">Хардуер</h2>
			<div class="row">
				<div class="text">
					<b>Само с процесора</b>
					<span class="muted small">Оставя видеокартата свободна за игри или видео.</span>
				</div>
				<Switch bind:checked={draft.cpuOnly} label="Само с процесора" />
			</div>
		</section>

		<section aria-labelledby="g-more">
			<h2 id="g-more">Поверителност и обновяване</h2>
			<div class="row">
				<div class="text">
					<b>Статистика за мрежата</b>
					<span class="muted small">
						{draft.join
							? 'Изпраща на собственика на мрежата по колко минути на час компютърът е бил свободен. Нищо друго.'
							: 'Само за мрежа с код: общата мрежа не получава такава статистика.'}
					</span>
				</div>
				<Switch
					bind:checked={draft.telemetry}
					disabled={!draft.join}
					label="Статистика за мрежата"
				/>
			</div>
			<div class="row">
				<div class="text">
					<b>Обновява се сам</b>
					<span class="muted small"
						>Приема само версии, подписани от проекта, и проверява всеки файл.</span
					>
				</div>
				<Switch
					checked={!draft.noUpdates}
					label="Обновява се сам"
					onchange={(e: Event) => (draft!.noUpdates = !(e.target as HTMLInputElement).checked)}
				/>
			</div>
		</section>
	</div>

	<div class="bar" class:shown={dirty || !!agent.busy || saved} aria-live="polite">
		{#if agent.busy}
			<span class="muted">{agent.busy}</span>
		{:else if saved}
			<span class="ok"><Icon name="check" size={16} />Настройките са приложени.</span>
		{:else}
			<span class="muted small">Агентът ще се рестартира с новите настройки за секунда.</span>
			<div class="actions">
				<button class="ghost" onclick={() => (draft = null)}>Откажи</button>
				<button onclick={apply} disabled={!networkReady}>Приложи</button>
			</div>
		{/if}
	</div>
	{#if agent.error}<p class="notice bad" role="alert">Не успя: {agent.error}</p>{/if}
{/if}

<style>
	.head {
		display: grid;
		gap: 6px;
		margin-bottom: 28px;
	}

	.groups {
		display: grid;
		gap: 36px;
		padding-bottom: 72px;
	}

	section h2 {
		font-size: var(--ui-small);
		font-weight: 600;
		color: var(--muted);
		letter-spacing: 0;
		margin-bottom: 4px;
	}

	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 32px;
		padding: 14px 0;
		border-bottom: 1px solid var(--border);
	}

	.row.stack {
		display: grid;
		justify-content: stretch;
		gap: 12px;
	}

	.text {
		display: grid;
		gap: 2px;
		max-width: 52ch;
	}

	.text b {
		font-weight: 560;
	}

	select {
		flex: none;
		width: auto;
		min-width: 168px;
	}

	.bar {
		position: sticky;
		bottom: 16px;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		min-height: 56px;
		padding: 10px 12px 10px 18px;
		border-radius: var(--radius);
		background: var(--glass-strong);
		border: 1px solid var(--border-strong);
		box-shadow: var(--shadow);
		-webkit-backdrop-filter: blur(16px);
		backdrop-filter: blur(16px);
		opacity: 0;
		transform: translateY(12px);
		pointer-events: none;
		transition:
			opacity var(--fast) var(--ease),
			transform var(--base) var(--ease);
	}

	.bar.shown {
		opacity: 1;
		transform: none;
		pointer-events: auto;
	}

	.actions {
		display: flex;
		gap: 8px;
	}

	.ok {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		color: var(--ok);
	}

	.notice {
		margin-top: 12px;
	}
</style>
