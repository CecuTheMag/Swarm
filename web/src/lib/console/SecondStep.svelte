<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { renderSVG } from 'uqr';
	import { api, failureText } from '#lib/api.ts';
	import { account } from '#lib/account.svelte.ts';
	import type { RecoveryCodes } from '#lib/protocol/RecoveryCodes.ts';
	import type { SecondStep } from '#lib/protocol/SecondStep.ts';
	import type { SecondStepKey } from '#lib/protocol/SecondStepKey.ts';
	import { appLink, grouped } from './second-step.ts';

	// The second step at sign-in (spec 0052): a code from an app on the phone.
	let { onchange }: { onchange?: () => void } = $props();

	let step = $state<SecondStep | null>(null);
	/** What is being done: proving it is them, adding the key, or keeping the new codes. */
	let doing = $state<'start' | 'scan' | 'off' | 'recovery' | null>(null);
	let password = $state('');
	let code = $state('');
	let key = $state<string | null>(null);
	let codes = $state<string[] | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let card = $state<HTMLElement>();

	const link = $derived(key && appLink(account.me?.email ?? '', key));
	const codesFile = $derived(
		codes &&
			`data:text/plain;charset=utf-8,${encodeURIComponent(
				[`Рояк, ${account.me?.email}`, ...codes].join('\r\n')
			)}`
	);

	const load = async () => (step = await api<SecondStep>('/api/me/second-step'));
	onMount(() => void load().catch((e) => (error = failureText(e))));

	/** Opens `what` and puts the cursor in its first field. */
	async function open(what: typeof doing) {
		doing = what;
		password = code = '';
		error = null;
		await tick();
		card?.querySelector<HTMLElement>('input:not([hidden]):not([readonly])')?.focus();
	}

	async function run(action: () => Promise<void>) {
		busy = true;
		error = null;
		try {
			await action();
		} catch (e) {
			error = failureText(e);
			code = '';
		} finally {
			busy = false;
		}
	}

	const submit = (event: SubmitEvent) => {
		event.preventDefault();
		void run(async () => {
			if (doing === 'start') {
				key = (await api<SecondStepKey>('/api/me/second-step', { body: { password } })).key;
				await open('scan');
				return;
			}
			if (doing === 'scan') {
				codes = (await api<RecoveryCodes>('/api/me/second-step/on', { body: { code } })).codes;
				key = null;
			} else if (doing === 'recovery') {
				const body = { password, code };
				codes = (await api<RecoveryCodes>('/api/me/second-step/recovery', { body })).codes;
			} else {
				await api('/api/me/second-step/off', { body: { password, code } });
			}
			await Promise.all([load(), account.refresh()]);
			await open(null);
			onchange?.();
		});
	};
</script>

<section class="card" id="second-step" bind:this={card} data-testid="second-step">
	<h2>Втора стъпка при влизане</h2>
	{#if codes}
		<p>
			<b>Включена е. Запазете тези кодове.</b> С всеки може да влезете веднъж, ако телефонът ви го няма.
			Няма да ги видите пак.
		</p>
		<ul class="codes" data-testid="recovery-codes">
			{#each codes as c (c)}<li>{c}</li>{/each}
		</ul>
		<div class="row">
			<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- a file made here -->
			<a class="button secondary" href={codesFile} download="royak-codes.txt">Изтегли</a>
			<button onclick={() => (codes = null)} data-testid="codes-kept">Запазих ги</button>
		</div>
	{:else if step}
		{#if doing === null}
			{#if step.on}
				<p class="muted">
					Включена е. При влизане се иска и код от телефона ви. Неизползвани кодове за
					възстановяване: {step.recovery_left}.
				</p>
				<div class="row">
					<button class="secondary" onclick={() => open('recovery')} data-testid="new-codes">
						Нови кодове за възстановяване
					</button>
					<button class="secondary" onclick={() => open('off')} data-testid="second-step-off">
						Изключи
					</button>
				</div>
			{:else}
				<p class="muted">
					Освен паролата, при влизане се иска код от телефона ви. Така откраднатата парола не стига,
					за да влезе някой друг.
				</p>
				{#if account.me?.second_step_first}
					<p class="notice">Нужна е, за да отворите „Администрация“.</p>
				{/if}
				<button onclick={() => open('start')} data-testid="second-step-start">Включи</button>
			{/if}
		{:else}
			<form onsubmit={submit}>
				{#if doing === 'scan' && key && link}
					<ol>
						<li>
							Инсталирайте на телефона си приложение за кодове: Google Authenticator, Microsoft
							Authenticator или друго.
						</li>
						<li>
							В него изберете добавяне на профил и сканирайте:
							<div class="qr" role="img" aria-label="QR код за приложението">
								<!-- eslint-disable-next-line svelte/no-at-html-tags -- an SVG drawn here from the key -->
								{@html renderSVG(link)}
							</div>
							<p class="small">
								На самия телефон:
								<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- opens the authenticator app -->
								<a href={link}>отворете приложението</a> или въведете ключа
								<code data-testid="second-step-key">{grouped(key)}</code>
							</p>
						</li>
						<li>Напишете шестте цифри, които то показва.</li>
					</ol>
				{:else}
					<input type="email" autocomplete="username" value={account.me?.email} readonly hidden />
					<label>
						Паролата ви
						<input
							type="password"
							autocomplete="current-password"
							required
							bind:value={password}
							data-testid="second-step-password"
						/>
					</label>
				{/if}
				{#if doing !== 'start'}
					<label>
						Код от приложението
						<input
							autocomplete="one-time-code"
							inputmode={doing === 'scan' ? 'numeric' : 'text'}
							autocapitalize="off"
							spellcheck="false"
							required
							maxlength="20"
							bind:value={code}
							data-testid="second-step-code"
						/>
					</label>
				{/if}
				{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
				<div class="row">
					<button
						type="submit"
						class:danger={doing === 'off'}
						disabled={busy}
						data-testid="second-step-go"
					>
						{doing === 'off' ? 'Изключи' : doing === 'recovery' ? 'Направи нови' : 'Напред'}
					</button>
					<button type="button" class="secondary" onclick={() => open(null)}>Отказ</button>
				</div>
			</form>
		{/if}
	{:else if error}
		<p class="notice bad" role="alert">{error}</p>
	{/if}
</section>

<style>
	.card,
	form {
		display: grid;
		gap: var(--s-3);
		justify-items: start;
	}
	form {
		width: 100%;
	}
	.card :global(:is(p, h2)) {
		margin: 0;
	}
	h2 {
		font-size: var(--text-lg);
	}
	label {
		width: 100%;
	}
	ol {
		display: grid;
		gap: var(--s-3);
		margin: 0;
		padding-left: 1.2em;
	}
	.qr {
		width: 200px;
		margin: var(--s-3) 0;
		padding: var(--s-2);
		background: #fff;
		border-radius: var(--radius-sm);
	}
	.qr :global(svg) {
		display: block;
		width: 100%;
	}
	code {
		overflow-wrap: anywhere;
	}
	.codes {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(130px, 1fr));
		gap: var(--s-2);
		width: 100%;
		margin: 0;
		padding: 0;
		list-style: none;
		font-family: ui-monospace, 'SF Mono', Menlo, Consolas, monospace;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-3);
	}
	.small {
		font-size: var(--text-sm);
	}
</style>
