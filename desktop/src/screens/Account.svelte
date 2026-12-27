<script lang="ts">
	import Icon from '$web/lib/ui/Icon.svelte';
	import { account, PUBLIC_SERVER } from '../lib/account.svelte';
	import { agent } from '../lib/agent.svelte';
	import { api } from '../lib/api';
	import { DEFAULTS, parseArgs, toArgs } from '../lib/view';

	let { go }: { go: (screen: 'jobs' | 'agent') => void } = $props();

	let email = $state('');
	let password = $state('');
	let code = $state('');
	let server = $state(PUBLIC_SERVER);
	let advanced = $state(false);
	let busy = $state(false);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		const ok = await account.signIn(server, email, password, account.needsCode ? code : undefined);
		busy = false;
		code = '';
		if (ok) password = '';
	}

	const ROLE: Record<string, string> = {
		owner: 'собственик',
		admin: 'администратор',
		viewer: 'наблюдател'
	};

	/** This computer's agent in this network: installed again with its join code. */
	const here = $derived(agent.status?.setup.network ?? null);
	function joinHere(code: string) {
		const o = agent.status ? parseArgs(agent.status.setup.args) : { ...DEFAULTS };
		agent.install(toArgs({ ...o, join: code }), 'Включва компютъра в мрежата…');
	}
</script>

<header class="head">
	<h1>{account.session ? 'Профил' : 'Вход'}</h1>
	<p class="muted">
		{account.session
			? 'Мрежите ви. Изберете една, за да пускате задачи и да работите с агента в нея.'
			: 'Със същия профил като в сайта: на училище, екип или институция.'}
	</p>
</header>

{#if !account.checked}
	<div class="skeleton" aria-busy="true"></div>
{:else if !account.session}
	<form class="signin" onsubmit={submit}>
		<label>
			Имейл
			<input type="text" bind:value={email} autocomplete="username" spellcheck="false" required />
		</label>
		<label>
			Парола
			<input type="password" bind:value={password} autocomplete="current-password" required />
		</label>
		{#if account.needsCode}
			<label>
				Код от приложението на телефона ви или код за възстановяване
				<input type="text" bind:value={code} autocomplete="one-time-code" spellcheck="false" required />
			</label>
		{/if}
		{#if advanced}
			<label>
				Сървър
				<input type="text" bind:value={server} spellcheck="false" />
			</label>
		{/if}
		{#if account.error}
			<p class="notice bad" role="alert"><Icon name="alert" size={18} />{account.error}</p>
		{/if}
		<div class="actions">
			<button type="submit" class="lg" disabled={busy || !email || !password}>
				{busy ? 'Влиза…' : 'Влез'}
			</button>
			{#if !advanced}
				<button type="button" class="ghost" onclick={() => (advanced = true)}>Друг сървър</button>
			{/if}
		</div>
		<p class="small muted">
			Профил се създава с покана от администратор на мрежа. Сесията се пази в ключодържателя на
			системата и изтича след 30 дни.
		</p>
	</form>
{:else}
	<section class="who">
		<div>
			<b>{account.session.me.name}</b>
			<span class="muted small">{account.session.me.email} · {account.session.server.replace('https://', '')}</span>
		</div>
		<button class="secondary" onclick={() => account.signOut()}>Изход</button>
	</section>

	<section aria-labelledby="nets-h">
		<h2 id="nets-h">Мрежи</h2>
		<ul class="nets">
			{#each account.networks as n (n.id)}
				{@const chosen = account.chosen?.id === n.id}
				<li class:chosen>
					<button class="plain pick" onclick={() => account.choose(n.id)} aria-pressed={chosen}>
						<span class="radio" aria-hidden="true"></span>
						<span class="name">
							<b>{n.name}</b>
							<span class="muted small"
								>{ROLE[n.role] ?? n.role} · {n.devices_online} от {n.devices_total} устройства на линия{n.paused
									? ' · на пауза'
									: ''}</span
							>
						</span>
					</button>
					<div class="row-actions">
						{#if !n.public && here === n.join_code}
							<span class="badge ok"><Icon name="check" size={14} />този компютър е тук</span>
						{:else if !n.public && agent.installed}
							<button class="sm secondary" disabled={!!agent.busy} onclick={() => joinHere(n.join_code)}
								>Включи този компютър</button
							>
						{/if}
						{#if chosen}
							<button class="sm ghost" onclick={() => go('jobs')}>Задачи</button>
							{#if !n.public}<button class="sm ghost" onclick={() => go('agent')}>Агент</button>{/if}
						{/if}
					</div>
				</li>
			{:else}
				<li class="muted">Още нямате мрежа. Създава се в сайта, в „Конзола“.</li>
			{/each}
		</ul>
		<button
			class="ghost sm"
			onclick={() => account.session && api.openPage(`${account.session.server}/app`)}
		>
			<Icon name="globe" size={16} />Конзолата в сайта: членове, правила, разписания
		</button>
	</section>
{/if}

<style>
	.head {
		display: grid;
		gap: 6px;
		margin-bottom: 28px;
	}

	.signin {
		display: grid;
		gap: 16px;
		max-width: 400px;
	}

	.signin input {
		width: 100%;
	}

	input[type='password'] {
		font: inherit;
		font-size: var(--ui-body);
		color: var(--text);
		background: var(--bg-elevated);
		border: 1px solid var(--border-strong);
		border-radius: var(--radius-sm);
		padding: 8px 12px;
		min-height: 36px;
	}

	input[type='password']:focus {
		outline: none;
		border-color: color-mix(in srgb, var(--brand) 70%, var(--border-strong));
		box-shadow: 0 0 0 4px var(--brand-soft);
	}

	.actions {
		display: flex;
		gap: 10px;
		align-items: center;
	}

	.who {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		padding: 16px 0;
		border-block: 1px solid var(--border);
		margin-bottom: 32px;
	}

	.who div {
		display: grid;
	}

	section h2 {
		margin-bottom: 10px;
	}

	.nets {
		list-style: none;
		padding: 0;
		margin: 0 0 16px;
	}

	.nets li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		padding: 10px 0;
		border-bottom: 1px solid var(--border);
	}

	.pick {
		flex: 1;
		display: flex;
		align-items: center;
		gap: 12px;
		text-align: left;
		min-width: 0;
		overflow: visible;
		white-space: normal;
	}

	.radio {
		flex: none;
		width: 16px;
		height: 16px;
		border-radius: 50%;
		border: 1.5px solid var(--border-strong);
		transition: border var(--fast) var(--ease);
	}

	.chosen .radio {
		border: 5px solid var(--brand);
	}

	.name {
		display: grid;
	}

	.name b {
		font-weight: 600;
	}

	.row-actions {
		display: flex;
		align-items: center;
		gap: 6px;
		flex: none;
	}

	.skeleton {
		height: 180px;
		border-radius: var(--radius);
		background: var(--fill);
	}
</style>
