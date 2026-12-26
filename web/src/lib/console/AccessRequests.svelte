<script lang="ts">
	import { onMount } from 'svelte';
	import { api, failureText } from '#lib/api.ts';
	import { accessRequests } from '#lib/console/requests.svelte.ts';
	import OneTimeLinkNote from '#lib/console/OneTimeLinkNote.svelte';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import type { OneTimeLink } from '#lib/protocol/OneTimeLink.ts';

	// Who asked for an account or a new password (spec 0044), for the platform admin.
	let made = $state<{ id: string; link: OneTimeLink } | null>(null);
	let error = $state<string | null>(null);

	async function run(action: () => Promise<unknown>) {
		error = null;
		try {
			await action();
			await accessRequests.reload();
		} catch (e) {
			error = failureText(e);
		}
	}
	onMount(() => void run(async () => {}));

	const answer = (id: string) =>
		run(async () => {
			made = {
				id,
				link: await api<OneTimeLink>(`/api/admin/access-requests/${id}/link`, { body: {} })
			};
		});
	const remove = (id: string) =>
		run(() => api(`/api/admin/access-requests/${id}`, { method: 'DELETE' }));

	const when = (ms: number) =>
		new Date(ms).toLocaleString('bg-BG', { dateStyle: 'medium', timeStyle: 'short' });
</script>

<section class="card" data-testid="access-requests">
	<h2>Молби ({accessRequests.waiting})</h2>
	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
	{#if accessRequests.list.length === 0}
		<p class="muted">Няма молби за достъп или нова парола.</p>
	{/if}
	{#each accessRequests.list as r (r.id)}
		<article data-testid="access-request" data-email={r.email}>
			<div>
				<strong>{r.name || r.email}</strong>
				<span class="muted">{r.name ? `${r.email} · ` : ''}{when(r.created_at)}</span>
				<p>
					{r.kind === 'password' ? 'Забравена парола.' : 'Иска достъп.'}
					{#if r.kind === 'password' && !r.has_account}
						Няма профил с този имейл: връзката ще е покана за нов.
					{:else if r.kind === 'access' && r.has_account}
						Вече има профил: връзката ще е за нова парола.
					{/if}
				</p>
				{#if r.note}<blockquote>{r.note}</blockquote>{/if}
				{#if r.answered_at}
					<p class="muted small">Връзка е създадена на {when(r.answered_at)}.</p>
				{/if}
			</div>
			<div class="row">
				<button
					class:secondary={r.answered_at !== null}
					class="sm"
					onclick={() => answer(r.id)}
					data-testid="answer-request"
				>
					{r.answered_at ? 'Нова връзка' : 'Създай връзка'}
				</button>
				<ConfirmButton label="Махни" confirm="Наистина ли?" onconfirm={() => remove(r.id)} />
			</div>
			{#if made?.id === r.id}<OneTimeLinkNote link={made.link} />{/if}
		</article>
	{/each}
</section>

<style>
	h2 {
		font-size: var(--text-lg);
	}
	article {
		display: grid;
		gap: var(--s-3);
		padding: var(--s-3) 0;
		border-top: 1px solid var(--border);
		overflow-wrap: anywhere;
	}
	p {
		margin: 0;
	}
	blockquote {
		margin: var(--s-1) 0 0;
		padding-left: var(--s-3);
		border-left: 2px solid var(--border);
		white-space: pre-line;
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
