<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { onMount, tick } from 'svelte';
	import { api, ApiFailure, failureText } from '#lib/api.ts';
	import { account } from '#lib/account.svelte.ts';
	import { flags } from '#lib/flags.svelte.ts';
	import Logo from '#lib/ui/Logo.svelte';

	let email = $state('');
	let password = $state('');
	/** Asked for after the password, by accounts with the second step on (spec 0052). */
	let code = $state('');
	let asking = $state<'app' | 'recovery' | null>(null);
	let codeField = $state<HTMLInputElement>();
	let error = $state<string | null>(null);
	let busy = $state(false);

	/** Where to go after signing in: only paths inside the console. */
	const next = $derived.by(() => {
		const n = page.url.searchParams.get('next');
		return n && n.startsWith('/app') ? n : resolve('/app');
	});

	onMount(async () => {
		void flags.load();
		// eslint-disable-next-line svelte/no-navigation-without-resolve -- `next` is a resolved console path
		if (await account.check().catch(() => null)) await goto(next, { replaceState: true });
	});

	async function ask(kind: 'app' | 'recovery') {
		asking = kind;
		code = '';
		error = null;
		await tick();
		codeField?.focus();
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		error = null;
		try {
			await api('/api/auth/login', {
				body: { email, password, ...(asking && { code }) }
			});
			await account.refresh();
			// eslint-disable-next-line svelte/no-navigation-without-resolve -- `next` is a resolved console path
			await goto(next, { replaceState: true });
		} catch (e) {
			if (e instanceof ApiFailure && e.status === 428) {
				await ask('app');
				return;
			}
			error = failureText(e);
			code = '';
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Вход · Рояк</title>
</svelte:head>

<main class="auth">
	<form class="card form" onsubmit={submit}>
		<Logo size={40} />
		<h1>Вход</h1>
		{#if asking === null}
			<p class="muted">Влезте, за да управлявате своите мрежи от устройства.</p>
			<label>
				Имейл
				<input
					type="email"
					autocomplete="email"
					required
					bind:value={email}
					data-testid="login-email"
				/>
			</label>
			<label>
				Парола
				<input
					type="password"
					autocomplete="current-password"
					required
					bind:value={password}
					data-testid="login-password"
				/>
			</label>
		{:else}
			<p class="muted">
				{asking === 'app'
					? 'Отворете приложението за кодове на телефона си и препишете шестте цифри за Рояк.'
					: 'Напишете един от кодовете, които запазихте, когато включихте втората стъпка. Всеки важи веднъж.'}
			</p>
			<label>
				{asking === 'app' ? 'Код от приложението' : 'Код за възстановяване'}
				<input
					autocomplete="one-time-code"
					inputmode={asking === 'app' ? 'numeric' : 'text'}
					autocapitalize="off"
					spellcheck="false"
					required
					maxlength="20"
					bind:value={code}
					bind:this={codeField}
					data-testid="login-code"
				/>
			</label>
		{/if}
		{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
		<button type="submit" class="lg" disabled={busy}>Влез</button>
		{#if asking}
			<nav class="ways" aria-label="Друг начин">
				{#if asking === 'app'}
					<button type="button" class="ghost sm" onclick={() => ask('recovery')}>
						Телефонът не е у мен
					</button>
				{:else}
					<button type="button" class="ghost sm" onclick={() => ask('app')}>
						Код от приложението
					</button>
				{/if}
				<button type="button" class="ghost sm" onclick={() => (asking = error = null)}>
					Назад
				</button>
			</nav>
			{#if asking === 'recovery'}
				<p class="muted small">
					Нямате и кодовете? Помолете администратора на платформата да изключи втората ви стъпка.
				</p>
			{/if}
		{:else if flags.on('access_requests')}
			<nav class="ways" aria-label="Без профил или парола">
				<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a query is added -->
				<a href={`${resolve('/access')}?for=password`}>Забравена парола</a>
				<a href={resolve('/access')}>Нямам профил, поискай достъп</a>
			</nav>
		{:else}
			<p class="muted small">
				Достъпът е с покана. Ако организацията ви вече ползва Рояк, помолете администратора ѝ за
				покана.
			</p>
		{/if}
	</form>
</main>

<style>
	.auth {
		max-width: 440px;
		padding-top: var(--s-7);
	}
	.form {
		display: grid;
		gap: var(--s-4);
		padding: var(--s-6) var(--s-5);
	}
	.form h1 {
		margin: var(--s-2) 0 0;
		font-size: var(--text-xl);
	}
	.form > p {
		margin: 0;
	}
	.ways {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: var(--s-2) var(--s-4);
		font-size: var(--text-sm);
	}
	.small {
		font-size: var(--text-xs);
	}
</style>
