<script lang="ts">
	import { api, failureText } from '#lib/api.ts';
	import { did, who } from '#lib/console/changes.ts';
	import type { JournalEntry } from '#lib/protocol/JournalEntry.ts';

	// Who changed what (spec 0053), newest first.
	let { path }: { path: string } = $props();

	/** As many as the server gives at once: a shorter page is the last one. */
	const PAGE = 50;
	let list = $state<JournalEntry[] | null>(null);
	let more = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function load(from: string, before: number | null) {
		busy = true;
		error = null;
		try {
			const page = await api<JournalEntry[]>(before === null ? from : `${from}?before=${before}`);
			// Another network was opened meanwhile.
			if (from !== path) return;
			list = before === null ? page : [...(list ?? []), ...page];
			more = page.length === PAGE;
		} catch (e) {
			if (from === path) error = failureText(e);
		} finally {
			if (from === path) busy = false;
		}
	}
	$effect(() => {
		list = null;
		void load(path, null);
	});

	const at = (ms: number) =>
		new Date(ms).toLocaleString('bg-BG', { dateStyle: 'medium', timeStyle: 'short' });
</script>

{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
{#if list?.length === 0}
	<p class="muted">Още няма промени.</p>
{:else if list}
	<ul data-testid="changes">
		{#each list as e (e.id)}
			<li>
				<span><b>{who(e)}</b> {did(e)}</span>
				<time class="muted" datetime={new Date(e.at).toISOString()}>{at(e.at)}</time>
			</li>
		{/each}
	</ul>
	{#if more}
		<button
			class="secondary"
			disabled={busy}
			onclick={() => load(path, list!.at(-1)!.id)}
			data-testid="changes-older"
		>
			Покажи по-стари
		</button>
	{/if}
{/if}

<style>
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: var(--s-1) var(--s-4);
		padding: var(--s-3) 0;
	}
	li + li {
		border-top: 1px solid var(--border);
	}
	li span {
		flex: 1 1 18rem;
		overflow-wrap: anywhere;
	}
	time {
		font-size: var(--text-sm);
	}
</style>
