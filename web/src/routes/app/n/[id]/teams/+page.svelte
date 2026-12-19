<script lang="ts">
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { api, failureText } from '#lib/api.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { TEAM_STATUS_TEXT, teamFinished } from '#lib/console/teams.ts';
	import { codeCatalogText } from '#lib/templates.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import type { CodeCatalog } from '#lib/protocol/CodeCatalog.ts';
	import type { TeamRun } from '#lib/protocol/TeamRun.ts';

	// One agent made of many computers (spec 0035): the network's team runs, and a goal
	// for a new one.
	const network = useNetwork();
	const id = $derived(page.params.id!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);
	const models = (JSON.parse(codeCatalogText) as CodeCatalog).models;

	let runs = $state<TeamRun[] | null>(null);
	let error = $state<string | null>(null);
	let model = $state(models[0]?.id ?? '');
	let goal = $state('');
	let tests = $state('');
	let starting = $state(false);
	const testsExample = "def test_score():\n    assert score('a1b2c3') == 6";

	async function load() {
		try {
			runs = await api<TeamRun[]>(`/api/networks/${id}/teams`);
			error = null;
		} catch (e) {
			error = failureText(e);
		}
	}
	$effect(() => {
		void load();
		const timer = setInterval(() => {
			if (runs?.some((r) => !teamFinished(r))) void load();
		}, 3000);
		return () => clearInterval(timer);
	});

	async function start(e: SubmitEvent) {
		e.preventDefault();
		starting = true;
		try {
			const run = await api<TeamRun>(`/api/networks/${id}/teams`, {
				body: { model, goal, ...(tests.trim() ? { tests } : {}) }
			});
			await goto(resolve('/app/n/[id]/teams/[run]', { id, run: run.id }));
		} catch (err) {
			error = failureText(err);
		} finally {
			starting = false;
		}
	}
</script>

<svelte:head>
	<title>Екипи · {network.view?.name} · Рояк</title>
</svelte:head>

<section class="card intro">
	<span class="icon"><Icon name="code" size={22} /></span>
	<div>
		<h2>Един агент от много компютри</h2>
		<p class="muted">
			Модел разделя целта на части. Компютрите на мрежата пишат частите едновременно, всяка част се
			проверява от два други, после частите се сглобяват в един модул и той се тества цял.
		</p>
	</div>
</section>

{#if admin && !network.view?.public}
	<form class="card form" onsubmit={start} data-testid="team-form">
		<h3>Нова цел</h3>
		<label>
			Модел
			<select bind:value={model} data-testid="team-model">
				{#each models as m (m.id)}<option value={m.id}>{m.name}</option>{/each}
			</select>
		</label>
		<label>
			Какво трябва да прави модулът
			<textarea
				rows="4"
				bind:value={goal}
				required
				maxlength="4096"
				data-testid="team-goal"
				placeholder="Функция score(s), която събира цифрите в низ; празен низ дава 0."></textarea>
		</label>
		<label>
			Тестове, на които целият модул трябва да отговаря (по желание)
			<textarea
				rows="5"
				bind:value={tests}
				spellcheck="false"
				class="mono"
				data-testid="team-tests"
				placeholder={testsExample}></textarea>
		</label>
		<div class="actions">
			<button type="submit" disabled={starting || !goal.trim()} data-testid="team-start">
				{starting ? 'Започва…' : 'Започни'}
			</button>
		</div>
	</form>
{/if}

{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

<section class="card">
	{#if !runs}
		<p class="muted">Зарежда се…</p>
	{:else if runs.length === 0}
		<p class="muted">Още няма екипна работа в тази мрежа.</p>
	{:else}
		<ul class="runs" data-testid="team-runs">
			{#each runs as r (r.id)}
				<li>
					<a href={resolve('/app/n/[id]/teams/[run]', { id, run: r.id })}>
						<span class="goal">{r.goal}</span>
						<span class="meta muted">
							{new Date(r.created_at).toLocaleString('bg')}
							{#if r.result}· {r.result.parts.length} части · {r.result.computers} компютъра{/if}
						</span>
					</a>
					<span
						class="badge"
						class:live={!teamFinished(r)}
						class:ok={r.status === 'done' && r.result?.solved}
						class:bad={r.status === 'failed' || (r.status === 'done' && !r.result?.solved)}
					>
						{r.status === 'done' && !r.result?.solved ? 'не минава' : TEAM_STATUS_TEXT[r.status]}
					</span>
				</li>
			{/each}
		</ul>
	{/if}
</section>

<style>
	section + section,
	form + section,
	section + form {
		margin-top: var(--s-4);
	}
	.intro {
		display: flex;
		gap: var(--s-3);
		align-items: flex-start;
	}
	.intro h2 {
		margin: 0;
		font-size: var(--text-lg);
	}
	.intro p {
		margin: 4px 0 0;
		max-width: 70ch;
	}
	.icon {
		display: grid;
		flex: none;
		place-items: center;
		width: 44px;
		height: 44px;
		border-radius: 12px;
		background: var(--brand-soft);
		color: var(--brand-ink);
	}
	.form {
		display: grid;
		gap: var(--s-3);
	}
	.form h3 {
		margin: 0;
	}
	.form label {
		display: grid;
		gap: var(--s-1, 4px);
	}
	.actions {
		display: flex;
		gap: var(--s-2);
	}
	.runs {
		display: grid;
		gap: var(--s-2);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.runs li {
		display: flex;
		gap: var(--s-3);
		align-items: center;
		justify-content: space-between;
	}
	.runs a {
		display: grid;
		min-width: 0;
		text-decoration: none;
	}
	.goal {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.meta {
		font-size: var(--text-sm);
	}
	.badge {
		flex: none;
	}
</style>
