<script lang="ts">
	// A network's jobs: the newest live, older ones a page at a time, and those put away
	// (spec 0038).
	import { page } from '$app/state';
	import { api, failureText } from '#lib/api.ts';
	import JobRow from '#lib/console/JobRow.svelte';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import type { CodeResult } from '#lib/protocol/CodeResult.ts';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';

	/** `jobs`: the newest, as the live view has them. */
	let { jobs }: { jobs: JobSummary[] } = $props();

	const PAGE = 50;
	const network = useNetwork();
	const id = $derived(page.params.id!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);

	let error = $state<string | null>(null);
	let older = $state<JobSummary[]>([]);
	/** Whether the last page asked for was the end of the list. */
	let end = $state(false);
	/** The oldest job reached so far; later pages go on from it. */
	let reached = $state<number | null>(null);
	$effect(() => {
		// The first view of the live list is a whole page; what is taken back out of the
		// hidden ones later may be far older and says nothing about the pages between.
		if (reached === null && jobs.length > 0) {
			reached = jobs[jobs.length - 1].created_at;
			end = jobs.length < PAGE;
		}
	});

	let hidden = $state<JobSummary[] | null>(null);
	let hiddenEnd = $state(true);
	let busy = $state(false);

	const newest = $derived(new Set(jobs.map((j) => j.id)));
	const listed = $derived([...jobs, ...older.filter((j) => !newest.has(j.id))]);
	const checkOf = (job: JobSummary) => {
		const check = (job.result as unknown as CodeResult | null)?.check_job;
		return check ? [...listed, ...(hidden ?? [])].find((j) => j.id === check) : undefined;
	};

	async function load(query: string) {
		return api<JobSummary[]>(`/api/networks/${id}/jobs?${query}`);
	}
	async function work(what: () => Promise<void>) {
		if (busy) return;
		busy = true;
		error = null;
		try {
			await what();
		} catch (e) {
			error = failureText(e);
		} finally {
			busy = false;
		}
	}
	/** `have` with a page after it: a page begins with the job the last one ended with. */
	function joined(have: JobSummary[], next: JobSummary[]) {
		const known = new Set(have.map((j) => j.id));
		return [...have, ...next.filter((j) => !known.has(j.id))];
	}

	const showOlder = () =>
		work(async () => {
			const next = await load(`until=${reached}`);
			older = joined(older, next);
			end = next.length < PAGE;
			if (next.length > 0) reached = next[next.length - 1].created_at;
		});
	const showHidden = (more = false) =>
		work(async () => {
			const have = more && hidden ? hidden : [];
			const last = have.at(-1);
			const next = await load(`hidden=true${last ? `&until=${last.created_at}` : ''}`);
			hidden = joined(have, next);
			hiddenEnd = next.length < PAGE;
		});

	/** A job was put away, taken back or deleted; the live list hears of it by itself. */
	function moved(job: JobSummary, to: 'hidden' | 'list' | 'gone') {
		older = older.filter((j) => j.id !== job.id);
		if (!hidden) return;
		hidden = hidden.filter((j) => j.id !== job.id);
		if (to === 'hidden') {
			hidden = [...hidden, { ...job, hidden: true }].sort((a, b) => b.created_at - a.created_at);
		}
	}

	const failed = $derived(
		listed.filter((j) => j.status === 'failed' && (j.owner_network_id ?? j.network_id) === id)
	);
	const hideFailed = () =>
		work(async () => {
			for (const job of failed) {
				await api(`/api/networks/${id}/jobs/${job.id}`, {
					method: 'PATCH',
					body: { hidden: true }
				});
				moved(job, 'hidden');
			}
		});
</script>

<section class="card">
	<div class="head">
		<h2>Задачи</h2>
		{#if admin && failed.length > 1}
			<ConfirmButton
				label="Скрий спрените и неуспешните ({failed.length})"
				confirm="Да се скрият ли {failed.length} задачи?"
				onconfirm={hideFailed}
				testid="hide-failed"
			/>
		{/if}
	</div>
	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
	{#if listed.length === 0}
		<p class="muted">
			{#if hidden?.length}
				Всички задачи са скрити.
			{:else}
				Няма задачи{admin ? '. Пуснете нова отгоре.' : '.'}
			{/if}
		</p>
	{:else}
		<ul class="jobs">
			{#each listed as job (job.id)}
				<JobRow
					{job}
					check={checkOf(job)}
					onerror={(e) => (error = e)}
					onmoved={(to) => moved(job, to)}
				/>
			{/each}
		</ul>
	{/if}
	<div class="more">
		{#if !end && reached !== null}
			<button class="secondary sm" disabled={busy} onclick={showOlder} data-testid="older-jobs">
				Покажи по-стари
			</button>
		{/if}
		<button
			class="secondary sm"
			aria-expanded={hidden !== null}
			onclick={() => (hidden ? (hidden = null) : showHidden())}
			data-testid="hidden-jobs"
		>
			{hidden ? 'Затвори скритите' : 'Скрити задачи'}
		</button>
	</div>
</section>

{#if hidden}
	<section class="card" data-testid="hidden-list">
		<h2>Скрити задачи</h2>
		{#if hidden.length === 0}
			<p class="muted">Няма скрити задачи.</p>
		{:else}
			<p class="muted small">
				Резултатите им са запазени. „Изтрий“ маха задачата и всичко изчислено в нея завинаги.
			</p>
			<ul class="jobs">
				{#each hidden as job (job.id)}
					<JobRow
						{job}
						check={checkOf(job)}
						onerror={(e) => (error = e)}
						onmoved={(to) => moved(job, to)}
					/>
				{/each}
			</ul>
			{#if !hiddenEnd}
				<button class="secondary sm" disabled={busy} onclick={() => showHidden(true)}>
					Покажи по-стари
				</button>
			{/if}
		{/if}
	</section>
{/if}

<style>
	section {
		margin-top: var(--s-4);
	}
	h2 {
		font-size: var(--text-lg);
		margin: 0 0 var(--s-3);
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		align-items: baseline;
		gap: 0 var(--s-3);
	}
	.jobs {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.small {
		font-size: var(--text-xs);
	}
	.more {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-3);
		align-items: center;
		margin-top: var(--s-3);
	}
</style>
