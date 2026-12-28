<script lang="ts">
	import { modelName } from '#lib/model-name.ts';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { api, failureText } from '#lib/api.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { GOALS, type Goal } from '#lib/console/goals.ts';
	import ReadyNote from '#lib/console/ReadyNote.svelte';
	import { TEAM_STATUS_TEXT, teamFinished, usualMs } from '#lib/console/teams.ts';
	import { aboutText } from '#lib/console/ready.ts';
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

	let goalField = $state<HTMLTextAreaElement>();
	/** A ready goal in the form below, to be changed before it starts. */
	function edit(g: Goal) {
		goal = g.goal;
		tests = g.tests;
		goalField?.focus();
	}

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

	const usual = $derived(runs && usualMs(runs));

	async function start(goal: string, tests: string) {
		starting = true;
		error = null;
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
	<title>Екипи · {network.name} · Рояк</title>
</svelte:head>

<section class="card intro">
	<span class="icon"><Icon name="code" size={22} /></span>
	<div>
		<h2>Един агент от много компютри</h2>
		<p class="muted">
			Модел разделя целта на части. Компютрите на мрежата пишат частите едновременно, всяка се
			проверява с тестове, после частите се сглобяват в един модул и той се тества цял.
		</p>
	</div>
</section>

{#if admin && !network.view?.public}
	<section class="card form">
		<h3>Опитайте с готова цел</h3>
		<ReadyNote
			template="code"
			{model}
			waits="Ако я пуснете сега, ще чака такъв компютър 10 минути и после ще се откаже."
			which="Трябва компютър с приложението на Рояк и модел за код. Браузър и телефон не могат."
		/>
		<p class="muted">
			Едно натискане стига: целта и тестовете ѝ са написани.
			{#if usual}Последните готови работи тук са отнели {aboutText(usual)}.{/if}
		</p>
		<ul class="goals">
			{#each GOALS as g (g.id)}
				<li>
					<div>
						<strong id="goal-{g.id}">{g.name}</strong>
						<p class="muted">{g.text}</p>
					</div>
					<div class="actions">
						<button
							type="button"
							disabled={starting}
							aria-describedby="goal-{g.id}"
							data-testid="goal-{g.id}"
							onclick={() => start(g.goal, g.tests)}
						>
							Пусни
						</button>
						<button
							type="button"
							class="secondary"
							aria-describedby="goal-{g.id}"
							onclick={() => edit(g)}
						>
							Промени
						</button>
					</div>
				</li>
			{/each}
		</ul>
	</section>
	<form
		class="card form"
		data-testid="team-form"
		onsubmit={(e) => {
			e.preventDefault();
			void start(goal, tests);
		}}
	>
		<h3>Ваша цел</h3>
		{#if models.length > 1}
			<label>
				Модел
				<select bind:value={model} data-testid="team-model">
					{#each models as m (m.id)}<option value={m.id}>{modelName(m.name)}</option>{/each}
				</select>
			</label>
		{/if}
		<label>
			Какво трябва да прави модулът
			<textarea
				rows="4"
				bind:this={goalField}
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
							{new Date(r.created_at).toLocaleString('bg-BG')}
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
	.form p {
		margin: 0;
	}
	.goals {
		display: grid;
		gap: var(--s-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.goals li {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-2) var(--s-4);
		align-items: center;
	}
	.goals li > div:first-child {
		flex: 1 1 210px;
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
