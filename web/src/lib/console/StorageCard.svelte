<script lang="ts">
	// How long the parts of finished jobs are kept, and what that would delete (spec 0039).
	import { api, failureText } from '#lib/api.ts';
	import { bytesText, countText } from '#lib/console/storage.ts';
	import type { NetworkView } from '#lib/protocol/NetworkView.ts';
	import type { StorageView } from '#lib/protocol/StorageView.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';

	let {
		view,
		owner,
		onsaved
	}: { view: NetworkView; owner: boolean; onsaved: (view: NetworkView) => void } = $props();

	const CHOICES: [number | null, string][] = [
		[null, 'Завинаги'],
		[90, '90 дни'],
		[30, '30 дни'],
		[7, '7 дни']
	];
	let picked = $state<{ days: number | null } | null>(null);
	const days = $derived(picked ? picked.days : view.keep_units_days);
	const changed = $derived(days !== view.keep_units_days);

	let storage = $state<StorageView | null>(null);
	let error = $state<string | null>(null);
	$effect(() => {
		const url = `/api/networks/${view.id}/storage${days === null ? '' : `?days=${days}`}`;
		let current = true;
		api<StorageView>(url).then(
			(s) => {
				if (current) storage = s;
			},
			(e) => {
				if (current) error = failureText(e);
			}
		);
		return () => (current = false);
	});

	async function save() {
		error = null;
		try {
			onsaved(
				await api<NetworkView>(`/api/networks/${view.id}`, {
					method: 'PATCH',
					body: { keep_units_days: days }
				})
			);
			picked = null;
		} catch (e) {
			error = failureText(e);
		}
	}
</script>

<section class="card" data-testid="storage">
	<h2>Място на сървъра</h2>
	{#if storage}
		<p data-testid="storage-used">
			Задачите на мрежата заемат <strong>{bytesText(storage.bytes)}</strong>.
		</p>
	{/if}
	<p class="muted small">
		Готовата задача пази и всички части, от които е сглобена. Те са нужни рядко, а заемат почти
		цялото място. Можете да ги пазите само известно време: резултатите, картините, отговорите и
		преписите остават завинаги.
	</p>
	<h3 id="keep-label">Колко време се пазят частите</h3>
	<div class="segmented" role="group" aria-labelledby="keep-label">
		{#each CHOICES as [value, label] (label)}
			<button
				type="button"
				aria-pressed={days === value}
				disabled={!owner}
				onclick={() => (picked = { days: value })}
				data-testid="keep-{value ?? 'all'}"
			>
				{label}
			</button>
		{/each}
	</div>
	{#if !owner}<p class="muted small">Променя го само собственик на мрежата.</p>{/if}
	{#if days !== null && storage}
		<p class="muted small" data-testid="storage-frees">
			{#if storage.free_units > 0}
				Сега това значи {countText(storage.free_units, 'част', 'части')} от {countText(
					storage.free_jobs,
					'задача',
					'задачи'
				)}: освобождават се {bytesText(storage.free_bytes)}. Изтриват се до час и не могат да се
				върнат.
			{:else}
				Сега няма какво да се изтрие: няма готови задачи отпреди повече от {days} дни с излишни части.
			{/if}
		</p>
	{/if}
	{#if changed}
		<div class="actions">
			{#if days === null}
				<button type="button" onclick={save} data-testid="save-keep">Пази завинаги</button>
			{:else}
				<ConfirmButton
					label="Пази {days} дни"
					confirm="Да се изтриват ли завинаги след това?"
					onconfirm={save}
					size="md"
					testid="save-keep"
				/>
			{/if}
			<button type="button" class="secondary" onclick={() => (picked = null)}>Откажи</button>
		</div>
	{/if}
	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
</section>

<style>
	section {
		margin-top: var(--s-4);
	}
	h2 {
		font-size: var(--text-lg);
		margin: 0 0 var(--s-3);
	}
	h3 {
		font-size: var(--text-sm);
		margin: var(--s-4) 0 var(--s-2);
	}
	p {
		margin: 0 0 var(--s-2);
	}
	.small {
		font-size: var(--text-sm);
		margin-top: var(--s-2);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-2);
		margin-top: var(--s-3);
	}
</style>
