<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { ApiFailure, api, failureText } from '#lib/api.ts';
	import { sameAnswer, unsupported } from '#lib/audit.ts';
	import { deviceDetail } from '#lib/device-name.ts';
	import type { AuditSample } from '#lib/protocol/AuditSample.ts';
	import type { DeviceInfo } from '#lib/protocol/DeviceInfo.ts';
	import type { JsonValue } from '#lib/protocol/serde_json/JsonValue.ts';
	import { ComputeClient } from '#lib/worker/compute-client.ts';
	import Icon from '#lib/ui/Icon.svelte';

	type Phase = 'loading' | 'computing' | 'same' | 'different' | 'none' | 'error';

	let phase = $state<Phase>('loading');
	let device = $state<DeviceInfo | null>(null);
	// Raw, not a reactive proxy: the parameters are posted to the compute worker.
	let sample = $state.raw<AuditSample | null>(null);
	let recomputed = $state.raw<JsonValue | null>(null);
	let elapsedMs = $state<number | null>(null);
	let message = $state<string | null>(null);
	let checked = $state(0);
	let matched = $state(0);

	const client = new ComputeClient(
		() => (message = 'Видеокартата спря да отговаря. Презаредете страницата и опитайте пак.')
	);
	onDestroy(() => client.terminate());

	/** Fetches an accepted unit, recomputes it on this device and compares the two answers. */
	async function check() {
		phase = 'loading';
		message = null;
		recomputed = null;
		elapsedMs = null;
		try {
			sample = await api<AuditSample>('/api/audit/sample');
			const why = unsupported(sample);
			if (why) {
				phase = 'error';
				message = why;
				return;
			}
			phase = 'computing';
			device ??= await client.init();
			// The compute worker refuses a kernel whose hash differs from the one in the
			// sample, so a unit is only ever recomputed by the kernel that computed it.
			const run = await client.run(
				{ id: sample.template, version: sample.version, sha256: sample.sha256 },
				sample.params
			);
			recomputed = run.output;
			elapsedMs = run.elapsed_ms;
			checked += 1;
			if (sameAnswer(recomputed, sample.output)) {
				matched += 1;
				phase = 'same';
			} else {
				phase = 'different';
			}
		} catch (e) {
			if (e instanceof ApiFailure && e.status === 404) {
				phase = 'none';
				return;
			}
			phase = 'error';
			message = failureText(e) || 'Нещо се обърка. Презаредете страницата и опитайте пак.';
		}
	}

	onMount(check);

	const text = (v: JsonValue | null) => (v === null ? '' : JSON.stringify(v));
	const verdict = $derived(
		{
			loading: 'Взема се част, приета от координатора…',
			computing: 'Устройството я изчислява…',
			same: 'Вашето устройство получи същия отговор, до последния бит.',
			different: 'Отговорите се различават!',
			none: 'Още няма приета част за проверка. Пуснете задача и опитайте пак.',
			error: 'Проверката не успя.'
		}[phase]
	);
</script>

<svelte:head>
	<title>Провери сам · Рояк</title>
</svelte:head>

<main class="verify">
	<header class="page-head">
		<span class="eyebrow">Провери сам</span>
		<h1>Не ни вярвайте. Пресметнете.</h1>
		<p>
			Координаторът ви дава част, която вече е приел за вярна. Вашето устройство я смята отново, с
			ядрото, което е в страницата, и двата отговора се сравняват. Сметките са целочислени, затова
			всяка разлика, дори в един бит, е грешка.
		</p>
	</header>

	<section
		class="card verdict"
		class:pass={phase === 'same'}
		class:fail={phase === 'different' || phase === 'error'}
	>
		<span class="verdict-icon" aria-hidden="true">
			{#if phase === 'loading' || phase === 'computing'}
				<span class="spinner"></span>
			{:else if phase === 'same'}
				<Icon name="check" size={28} />
			{:else}
				<Icon name="alert" size={28} />
			{/if}
		</span>
		<div class="verdict-text">
			<p data-testid="verify-status" data-state={phase}>
				<strong>{verdict}</strong>
			</p>
			{#if message}<p class="bad small">{message}</p>{/if}
		</div>
		<button
			type="button"
			class="again"
			onclick={check}
			disabled={phase === 'loading' || phase === 'computing'}
		>
			Друга част
		</button>
	</section>

	{#if sample}
		<div class="card answers" data-testid="verify-details">
			<dl>
				<dt>Приетият отговор</dt>
				<dd><code data-testid="verify-accepted">{text(sample.output)}</code></dd>
				<dt>Вашият отговор</dt>
				<dd>
					<code data-testid="verify-recomputed" class:bad={phase === 'different'}>
						{text(recomputed) || '…'}
					</code>
				</dd>
			</dl>
			<p class="muted small">
				Задача <code>{sample.template}</code>, част <code>{sample.unit_id.slice(0, 8)}</code>, ядро
				<code>{sample.sha256.slice(0, 12)}</code>{#if elapsedMs !== null}, изчислена за {elapsedMs} мс{/if}.
			</p>
		</div>
	{/if}

	<div class="facts">
		<div class="card stat">
			<div class="value" data-testid="verify-matched">{matched} от {checked}</div>
			<div class="label">части, пресметнати от вас и съвпаднали</div>
		</div>
		<div class="card stat">
			<div class="value small-value">
				{device ? (device.backend === 'webgpu' ? 'Видеокарта' : 'Процесор') : '—'}
			</div>
			<div class="label">{device ? deviceDetail(device) : 'устройство'}</div>
		</div>
	</div>

	<p class="muted small note">
		Проверяват се само части с целочислени сметки (π и невронни мрежи), от общата мрежа.
		Изобразяването и разписанията се сравняват с допуск или с повторно оценяване от координатора.
	</p>
</main>

<style>
	.verify {
		max-width: 900px;
		display: grid;
		gap: var(--s-4);
	}
	.verdict {
		display: flex;
		align-items: center;
		gap: var(--s-4);
		padding: var(--s-5);
		transition: background-color var(--slow) var(--ease);
	}
	.verdict-text {
		flex: 1;
		min-width: 0;
	}
	.verdict p {
		margin: 0;
		font-size: var(--text-lg);
	}
	.verdict .small {
		font-size: var(--text-sm);
		margin-top: 4px;
		overflow-wrap: anywhere;
	}
	.verdict-icon {
		flex: none;
		display: grid;
		place-items: center;
		width: 56px;
		height: 56px;
		border-radius: 50%;
		background: rgb(118 118 128 / 0.12);
		color: var(--muted);
		transition:
			background-color var(--slow) var(--ease),
			color var(--slow) var(--ease),
			transform var(--slow) var(--ease);
	}
	.pass .verdict-icon {
		background: var(--ok-soft);
		color: var(--ok);
		transform: scale(1.04);
	}
	.fail .verdict-icon {
		background: var(--bad-soft);
		color: var(--bad);
	}
	.spinner {
		width: 24px;
		height: 24px;
		border-radius: 50%;
		border: 3px solid rgb(118 118 128 / 0.25);
		border-top-color: var(--brand);
		animation: turn 0.9s linear infinite;
	}
	@keyframes turn {
		to {
			transform: rotate(360deg);
		}
	}
	.again {
		flex: none;
	}
	.answers {
		padding: var(--s-5);
	}
	.answers dl {
		margin: 0 0 var(--s-3);
		display: grid;
		gap: var(--s-1);
	}
	.answers dt {
		font-size: var(--text-sm);
		color: var(--muted);
	}
	.answers dd {
		margin: 0 0 var(--s-3);
	}
	.answers code {
		overflow-wrap: anywhere;
	}
	.facts {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: var(--s-4);
	}
	.facts .label {
		overflow-wrap: anywhere;
	}
	.small-value {
		font-size: var(--text-lg);
	}
	.small {
		font-size: var(--text-sm);
	}
	@media (max-width: 640px) {
		.facts {
			grid-template-columns: 1fr;
		}
		.verdict {
			flex-wrap: wrap;
		}
		.verdict-text {
			flex: 1 1 12rem;
		}
		/* The button gets a row of its own, so the verdict keeps a readable width. */
		.again {
			flex: 1 1 100%;
		}
	}
	@media (max-width: 760px) {
		.eyebrow {
			display: none;
		}
	}
</style>
