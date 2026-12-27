<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureText } from '#lib/api.ts';
	import { account } from '#lib/account.svelte.ts';
	import SecondStep from '#lib/console/SecondStep.svelte';
	import Sessions from '#lib/console/Sessions.svelte';

	// One's own account (specs 0044, 0052): name, password, second step, sessions, leaving.
	let sessions = $state<Sessions>();
	let name = $state(account.me?.name ?? '');
	let current = $state('');
	let password = $state('');
	let confirmation = $state('');
	let leaving = $state(false);
	/** What was last done, or refused, and in which card to say it. */
	let said = $state<{ card: string; text: string; bad?: boolean } | null>(null);
	let busy = $state(false);

	async function act(card: string, done: string, action: () => Promise<unknown>) {
		busy = true;
		said = null;
		try {
			await action();
			said = { card, text: done };
			return true;
		} catch (e) {
			said = { card, text: failureText(e), bad: true };
			return false;
		} finally {
			busy = false;
		}
	}

	async function rename(event: SubmitEvent) {
		event.preventDefault();
		await act('name', 'Името е запазено.', async () => {
			await api('/api/me', { method: 'PATCH', body: { name } });
			await account.refresh();
		});
	}

	async function change(event: SubmitEvent) {
		event.preventDefault();
		const ok = await act(
			'password',
			'Паролата е сменена. На другите устройства трябва да влезете отново.',
			() => api('/api/me/password', { body: { current, password } })
		);
		if (ok) {
			current = password = '';
			await sessions?.load();
		}
	}

	async function remove(event: SubmitEvent) {
		event.preventDefault();
		const ok = await act('delete', '', () =>
			api('/api/me/delete', { body: { password: confirmation } })
		);
		if (!ok) return;
		await goto(resolve('/'), { replaceState: true });
		await account.refresh();
	}
</script>

<svelte:head>
	<title>Моят профил · Рояк</title>
</svelte:head>

{#snippet result(card: string)}
	{#if said?.card === card && said.text}
		<p class="notice" class:bad={said.bad} role={said.bad ? 'alert' : 'status'}>{said.text}</p>
	{/if}
{/snippet}

<header class="page-head">
	<span class="eyebrow">Профил</span>
	<h1>Моят профил</h1>
	<p>Влизате с {account.me?.email}.</p>
</header>

<div class="cards">
	<form class="card" onsubmit={rename}>
		<h2>Име</h2>
		<label>
			Така ви виждат хората в мрежите ви
			<input autocomplete="name" required maxlength="80" bind:value={name} data-testid="me-name" />
		</label>
		{@render result('name')}
		<button type="submit" disabled={busy || name.trim() === account.me?.name}>Запази</button>
	</form>

	<form class="card" onsubmit={change}>
		<h2>Парола</h2>
		<input type="email" autocomplete="username" value={account.me?.email} readonly hidden />
		<label>
			Сегашна парола
			<input
				type="password"
				autocomplete="current-password"
				required
				bind:value={current}
				data-testid="me-current"
			/>
		</label>
		<label>
			Нова парола (поне 10 знака)
			<input
				type="password"
				autocomplete="new-password"
				minlength="10"
				required
				bind:value={password}
				data-testid="me-password"
			/>
		</label>
		{@render result('password')}
		<button type="submit" disabled={busy}>Смени паролата</button>
	</form>

	<SecondStep onchange={() => sessions?.load()} />
	<Sessions bind:this={sessions} />

	<div class="card">
		<h2>Моите данни</h2>
		<p class="muted">
			Един файл с всичко, което пазим за вас: профил, мрежи, къде сте влезли, какво сте променяли.
			<a href={resolve('/privacy')}>Какво пазим и докога</a>
		</p>
		<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- a file of the coordinator, not a page -->
		<a class="button secondary" href="/api/me/export" download data-testid="me-export">
			Изтегли моите данни
		</a>
	</div>

	<form class="card" onsubmit={remove}>
		<h2>Изтриване на профила</h2>
		<p class="muted">
			Името, имейлът и паролата ви се изтриват веднага и това не може да се върне. Мрежите, задачите
			и разписанията остават за другите хора в тях.
		</p>
		{#if leaving}
			<label>
				Паролата ви, за потвърждение
				<input
					type="password"
					autocomplete="current-password"
					required
					bind:value={confirmation}
					data-testid="me-confirm"
				/>
			</label>
		{/if}
		{@render result('delete')}
		{#if leaving}
			<div class="row">
				<button type="submit" class="danger" disabled={busy} data-testid="me-delete">
					Изтрий профила ми
				</button>
				<button type="button" class="secondary" onclick={() => (leaving = false)}>Отказ</button>
			</div>
		{:else}
			<button type="button" class="secondary" onclick={() => (leaving = true)}>
				Искам да изтрия профила си
			</button>
		{/if}
	</form>
</div>

<style>
	.cards {
		display: grid;
		gap: var(--s-4);
		max-width: 560px;
	}
	.card {
		display: grid;
		gap: var(--s-3);
		justify-items: start;
	}
	.card > :global(*) {
		margin: 0;
	}
	h2 {
		font-size: var(--text-lg);
	}
	label {
		width: 100%;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-3);
	}
</style>
