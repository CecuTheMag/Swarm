<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import { api, failureText, isMissing } from '#lib/api.ts';
	import { account } from '#lib/account.svelte.ts';
	import AuthCard from '#lib/ui/AuthCard.svelte';
	import type { PasswordLinkInfo } from '#lib/protocol/PasswordLinkInfo.ts';

	// A one-time link for a new password (spec 0044).
	const path = `/api/password-links/${encodeURIComponent(page.params.token!)}`;
	let info = $state<PasswordLinkInfo | null>(null);
	let missing = $state(false);
	let password = $state('');
	let error = $state<string | null>(null);
	let busy = $state(false);

	onMount(async () => {
		try {
			info = await api<PasswordLinkInfo>(path);
		} catch (e) {
			if (isMissing(e)) missing = true;
			else error = failureText(e);
		}
	});

	async function set(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		error = null;
		try {
			await api(path, { body: { password } });
			await account.refresh();
			// With the second step on, the code is still to be given.
			await goto(resolve(account.me ? '/app' : '/login'), { replaceState: true });
		} catch (e) {
			if (isMissing(e)) missing = true;
			else error = failureText(e);
		} finally {
			busy = false;
		}
	}
</script>

{#if missing}
	<AuthCard title="Връзката вече не важи">
		<p class="muted">
			Използвана е, изтекла е или има по-нова. Ако вече сте задали паролата, просто влезте.
		</p>
		<a class="button" href={resolve('/login')}>Към входа</a>
		<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a query is added -->
		<a class="button secondary" href={`${resolve('/access')}?for=password`}>Поискай нова връзка</a>
	</AuthCard>
{:else}
	<AuthCard title="Нова парола" onsubmit={set}>
		{#if info}
			<p class="muted">За профила на {info.name} ({info.email}).</p>
			<!-- The browser's password manager saves the new password under this email. -->
			<input type="email" autocomplete="username" value={info.email} readonly hidden />
			<label>
				Нова парола (поне 10 знака)
				<input
					type="password"
					autocomplete="new-password"
					minlength="10"
					required
					bind:value={password}
					data-testid="new-password"
				/>
			</label>
			<p class="muted small">Ще излезете от Рояк на всички други устройства.</p>
			<button type="submit" class="lg" disabled={busy}>Запази и влез</button>
		{/if}
		{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
	</AuthCard>
{/if}

<style>
	.small {
		font-size: var(--text-xs);
	}
</style>
