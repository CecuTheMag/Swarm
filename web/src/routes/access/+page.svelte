<script lang="ts">
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText } from '#lib/api.ts';
	import { KEEP } from '#lib/privacy.ts';
	import AuthCard from '#lib/ui/AuthCard.svelte';

	// Asking the platform admin for an account, or for a new password (spec 0044). The
	// answer says nothing about whether there is an account with this email.
	const forgotten = $derived(page.url.searchParams.get('for') === 'password');
	let email = $state('');
	let name = $state('');
	let note = $state('');
	let error = $state<string | null>(null);
	let busy = $state(false);
	let asked = $state(false);

	async function ask(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		error = null;
		try {
			await api('/api/access-requests', {
				body: { kind: forgotten ? 'password' : 'access', email, name, note }
			});
			asked = true;
		} catch (e) {
			error = failureText(e);
		} finally {
			busy = false;
		}
	}
</script>

{#if asked}
	<AuthCard title="Молбата е изпратена">
		<p data-testid="asked" role="status">
			{forgotten
				? 'Ако има профил с този имейл, администраторът ще ви изпрати връзка за нова парола.'
				: 'Администраторът ще ви изпрати връзка, с която сами създавате профила си.'}
		</p>
		<p class="muted">
			Връзката идва от човек, а не автоматично, затова може да отнеме до ден. Проверявайте {email}.
		</p>
		<a class="button secondary" href={resolve('/login')}>Към входа</a>
	</AuthCard>
{:else}
	<AuthCard title={forgotten ? 'Забравена парола' : 'Поискай достъп'} onsubmit={ask}>
		<p class="muted">
			{forgotten
				? 'Напишете имейла, с който влизате. Ще получите връзка, с която сами избирате нова парола.'
				: 'За да пускате задачи и да управлявате компютри. За да помагате с устройството си, профил не трябва.'}
		</p>
		<label>
			Имейл
			<input
				type="email"
				autocomplete="email"
				required
				bind:value={email}
				data-testid="ask-email"
			/>
		</label>
		{#if !forgotten}
			<label>
				Име
				<input
					autocomplete="name"
					required
					maxlength="80"
					bind:value={name}
					data-testid="ask-name"
				/>
			</label>
			<label>
				Училище или организация и за какво ви трябва
				<textarea rows="3" maxlength="500" bind:value={note} data-testid="ask-note"></textarea>
			</label>
		{/if}
		{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
		<p class="muted">
			Молбата се пази най-много {KEEP.requestDays} дни.
			<a href={resolve('/privacy')}>Какво пазим за вас</a>
		</p>
		<button type="submit" class="lg" disabled={busy}>Изпрати</button>
		<p class="muted small">
			Вижда го само администраторът на платформата. Изтрива се след 30 дни.
			<a href={resolve('/login')}>Към входа</a>
		</p>
	</AuthCard>
{/if}

<style>
	.small {
		font-size: var(--text-xs);
	}
</style>
