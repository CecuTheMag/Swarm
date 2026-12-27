<script lang="ts">
	import { onMount } from 'svelte';
	import { api, failureText, isMissing } from '#lib/api.ts';
	import type { SessionView } from '#lib/protocol/SessionView.ts';

	// Where the account is open (spec 0052).
	let list = $state<SessionView[]>([]);
	let error = $state<string | null>(null);
	let done = $state(false);
	/** The latest few are enough to notice a stranger; the rest on request. */
	const FEW = 5;
	let all = $state(false);
	let busy = $state(false);

	export const load = async () => {
		try {
			list = await api<SessionView[]>('/api/me/sessions');
		} catch (e) {
			error = failureText(e);
		}
	};
	onMount(load);

	async function end(path: string, init: { method?: string; body?: unknown }) {
		busy = true;
		error = null;
		done = false;
		try {
			await api(path, init);
			done = true;
		} catch (e) {
			// Ended meanwhile, which is what was wanted.
			if (!isMissing(e)) error = failureText(e);
		}
		await load();
		busy = false;
	}

	const at = (ms: number) =>
		new Date(ms).toLocaleString('bg-BG', { dateStyle: 'medium', timeStyle: 'short' });
</script>

<section class="card" data-testid="sessions">
	<h2>Къде сте влезли</h2>
	<ul>
		{#each all ? list : list.slice(0, FEW) as s (s.id)}
			<li data-testid="session">
				<div>
					<b>{s.device || 'Непознато устройство'}</b>
					<span class="muted small">
						{#if s.this}Тук, от {at(s.since)}{:else}Последно на {at(s.last_used)}{/if}
					</span>
				</div>
				{#if !s.this}
					<button
						class="secondary sm"
						disabled={busy}
						onclick={() => end(`/api/me/sessions/${s.id}`, { method: 'DELETE' })}
						aria-label={`Излез от ${s.device || 'непознато устройство'}`}
					>
						Излез
					</button>
				{/if}
			</li>
		{/each}
	</ul>
	{#if !all && list.length > FEW}
		<button class="ghost sm" onclick={() => (all = true)}>Покажи всички ({list.length})</button>
	{/if}
	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
	{#if done && list.length === 1}<p class="notice" role="status">
			Готово. Влезли сте само тук.
		</p>{/if}
	{#if list.length > 1}
		<p class="muted">Ако не познавате някое, излезте от него и сменете паролата си.</p>
		<button
			class="secondary"
			onclick={() => end('/api/me/sign-out-others', { body: {} })}
			disabled={busy}
			data-testid="me-others"
		>
			Излез навсякъде другаде
		</button>
	{/if}
</section>

<style>
	.card {
		display: grid;
		gap: var(--s-3);
		justify-items: start;
	}
	.card :global(:is(p, h2)) {
		margin: 0;
	}
	h2 {
		font-size: var(--text-lg);
	}
	ul {
		width: 100%;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--s-3);
		padding: var(--s-2) 0;
	}
	li + li {
		border-top: 1px solid var(--border);
	}
	li div {
		display: grid;
	}
	.small {
		font-size: var(--text-sm);
	}
</style>
