<script lang="ts">
	import Logo from '$web/lib/ui/Logo.svelte';
	import Icon from '$web/lib/ui/Icon.svelte';
	import ConfirmButton from '$web/lib/ui/ConfirmButton.svelte';
	import { agent } from '../lib/agent.svelte';
	import { api } from '../lib/api';

	const SITE = 'https://swarmrelay.duckdns.org';
	const SOURCE = 'https://github.com/CecuTheMag/Swarm';
	const s = $derived(agent.status);
	let stats = $state<{ units_decided: number; jobs_done: number; devices: number } | null>(null);

	$effect(() => {
		if (s && !s.setup.network)
			api
				.networkStats(s.setup.url)
				.then((v) => (stats = v))
				.catch(() => {});
	});
</script>

<div class="about">
	<div class="mark"><Logo size={72} /></div>
	<h1>Рояк</h1>
	<p class="version tnum">
		Версия {s?.setup.version ?? '—'}
		{#if s?.update}<span class="badge live">излязла е {s.update}</span>{/if}
	</p>
	<p class="what">
		Доброволен суперкомпютър: телефони и компютри дават свободното си време за общи изчисления,
		а всеки резултат се проверява от други устройства.
	</p>
	{#if stats}
		<p class="small muted tnum">
			В общата мрежа сега: {stats.devices} устройства · {stats.units_decided.toLocaleString(
				'bg-BG'
			)} проверени части · {stats.jobs_done} завършени задачи
		</p>
	{/if}

	<div class="links">
		<button class="secondary" onclick={() => api.openPage(SITE)}>
			<Icon name="globe" size={16} />Сайтът
		</button>
		<button class="secondary" onclick={() => api.openPage(`${SOURCE}/blob/main/docs/agent.md`)}>
			<Icon name="info" size={16} />Как работи
		</button>
		<button class="secondary" onclick={() => api.openPage(SOURCE)}>
			<Icon name="code" size={16} />Изходен код
		</button>
	</div>
</div>

<section class="remove" aria-labelledby="remove-h">
	<div>
		<h2 id="remove-h">Премахване</h2>
		<p class="small muted">
			Спира изчисленията и изтрива всичко, което пази на компютъра: идентификатора, настройките и
			дневника. Приложението остава, за да го включите отново.
		</p>
	</div>
	<ConfirmButton
		label={agent.busy ?? 'Премахни от компютъра'}
		confirm="Сигурни ли сте? Натиснете отново"
		onconfirm={() => agent.uninstall()}
		size="md"
	/>
</section>
<p class="license small muted">Свободен софтуер с лиценз GPL-3.0.</p>

<style>
	.about {
		display: grid;
		justify-items: center;
		text-align: center;
		gap: 10px;
		padding: 24px 0 40px;
	}

	.mark {
		margin-bottom: 6px;
	}

	h1 {
		font-size: 2.25rem;
	}

	.version {
		display: flex;
		align-items: center;
		gap: 10px;
		color: var(--muted);
	}

	.what {
		max-width: 52ch;
		margin-top: 6px;
		text-wrap: pretty;
	}

	.links {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: 8px;
		margin-top: 16px;
	}

	.remove {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 32px;
		padding: 20px 0;
		border-top: 1px solid var(--border);
		border-bottom: 1px solid var(--border);
	}

	.remove h2 {
		margin-bottom: 4px;
	}

	.remove p {
		max-width: 56ch;
	}

	.license {
		margin-top: 16px;
		text-align: center;
	}
</style>
