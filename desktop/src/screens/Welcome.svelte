<script lang="ts">
	// First run: no agent on this computer. One screen, three choices, one button.
	import Logo from '$web/lib/ui/Logo.svelte';
	import Icon from '$web/lib/ui/Icon.svelte';
	import NetworkPicker from '../lib/ui/NetworkPicker.svelte';
	import { agent } from '../lib/agent.svelte';
	import { DEFAULTS, PUBLIC_URL, toArgs } from '../lib/view';

	let { onskip }: { onskip: () => void } = $props();

	let join = $state<string | null>(null);
	let ready = $state(true);
	let when = $state<'idle' | 'always'>('idle');
	let power = $state(75);

	function start() {
		agent.install(toArgs({ ...DEFAULTS, join, when, power }), 'Включва компютъра…');
	}
</script>

<div class="welcome">
	<section class="intro">
		<Logo size={56} />
		<h1>Дайте свободното време на компютъра си за обща цел</h1>
		<p class="lead">
			Рояк свързва телефони и компютри в един суперкомпютър за училища, екипи и наука. Вашият
			компютър поема малки части от големи задачи.
		</p>
		<ul>
			<li>
				<Icon name="user" size={18} /><span
					><b>Не ви пречи.</b> Изчислява, докато не го ползвате, и спира веднага щом го докоснете.</span
				>
			</li>
			<li>
				<Icon name="shield" size={18} /><span
					><b>Нищо ваше не излиза.</b> Чуждият код работи в затворена среда, без достъп до файловете
					ви.</span
				>
			</li>
			<li>
				<Icon name="check" size={18} /><span
					><b>Всеки резултат се проверява</b> от други устройства, преди да влезе в задачата.</span
				>
			</li>
		</ul>
	</section>

	<section class="form" aria-labelledby="setup-h">
		<h2 id="setup-h">Включване</h2>

		<div class="field">
			<span class="label">Мрежа</span>
			<NetworkPicker url={PUBLIC_URL} bind:code={join} bind:ready />
		</div>

		<div class="field">
			<span class="label" id="when-l">Кога</span>
			<div class="segmented" role="radiogroup" aria-labelledby="when-l">
				<button role="radio" aria-checked={when === 'idle'} onclick={() => (when = 'idle')}
					>Когато е свободен</button
				>
				<button role="radio" aria-checked={when === 'always'} onclick={() => (when = 'always')}
					>Винаги</button
				>
			</div>
		</div>

		<div class="field">
			<span class="label" id="power-l">Мощност</span>
			<div class="segmented" role="radiogroup" aria-labelledby="power-l">
				{#each [25, 50, 75, 100] as p (p)}
					<button role="radio" aria-checked={power === p} onclick={() => (power = p)}
						>{p} %</button
					>
				{/each}
			</div>
			<span class="small muted">Дял от времето, в който изчислява. Променя се по всяко време.</span>
		</div>

		<button class="lg go" onclick={start} disabled={!ready || !!agent.busy}>
			{#if agent.busy}{agent.busy}{:else}Включи компютъра<Icon name="arrow" size={18} />{/if}
		</button>
		{#if agent.error}
			<p class="notice bad" role="alert"><Icon name="alert" size={18} />Не успя: {agent.error}</p>
		{:else}
			<p class="small muted fine">
				Агентът тръгва с компютъра и работи на заден план. Спирате го от тук или от иконата в
				лентата горе.
			</p>
		{/if}
		<button class="ghost skip" onclick={onskip} disabled={!!agent.busy}>
			Само вход в профила — без да включвам компютъра
		</button>
	</section>
</div>

<style>
	.welcome {
		display: grid;
		grid-template-columns: minmax(0, 1.05fr) minmax(0, 1fr);
		gap: 56px;
		align-items: center;
		height: 100vh;
		max-width: 1040px;
		margin: 0 auto;
		padding: 56px 56px 40px;
		overflow-y: auto;
	}

	.intro {
		display: grid;
		gap: 18px;
		justify-items: start;
	}

	.intro h1 {
		font-size: 2.375rem;
		line-height: 1.08;
		letter-spacing: -0.035em;
		max-width: 16ch;
	}

	.lead {
		font-size: 1.0625rem;
		color: var(--muted);
		max-width: 46ch;
		text-wrap: pretty;
	}

	ul {
		list-style: none;
		margin: 8px 0 0;
		padding: 0;
		display: grid;
		gap: 12px;
		max-width: 48ch;
	}

	li {
		display: flex;
		gap: 12px;
		color: var(--muted);
	}

	li :global(svg) {
		flex: none;
		margin-top: 2px;
		color: var(--brand-ink);
	}

	li b {
		color: var(--text);
		font-weight: 600;
	}

	.form {
		display: grid;
		gap: 22px;
		padding: 28px;
		border-radius: var(--radius-lg);
		background: var(--bg-elevated);
		border: 1px solid var(--border);
		box-shadow:
			inset 0 1px 0 var(--glass-highlight),
			var(--shadow);
	}

	.field {
		display: grid;
		gap: 8px;
		justify-items: start;
	}

	.label {
		font-size: var(--ui-small);
		font-weight: 600;
		color: var(--muted);
	}

	.go {
		width: 100%;
		margin-top: 4px;
	}

	.skip {
		justify-self: center;
		font-size: var(--ui-small);
		color: var(--muted);
	}

	.fine {
		text-align: center;
		text-wrap: balance;
	}

	@media (max-width: 900px) {
		.welcome {
			grid-template-columns: 1fr;
			align-items: start;
			height: auto;
			min-height: 100vh;
		}
	}
</style>
