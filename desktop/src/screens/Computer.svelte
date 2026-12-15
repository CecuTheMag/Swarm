<script lang="ts">
	import Icon from '$web/lib/ui/Icon.svelte';
	import Offline from './Offline.svelte';
	import { agent } from '../lib/agent.svelte';
	import { kindIcon, kindName, memory } from '../lib/view';
	import { api } from '../lib/api';
	import { actionLabel, byLabel, checkLabel } from '$web/lib/console/heal';
	import type { Incident } from '$web/lib/protocol/Incident';

	let incidents = $state<Incident[] | null>(null);
	$effect(() => {
		const load = () =>
			api
				.heal()
				.then((list) => (incidents = list))
				.catch(() => {});
		load();
		const every = setInterval(load, 30_000);
		return () => clearInterval(every);
	});
	const when = (ms: number) =>
		new Date(ms).toLocaleString('bg-BG', {
			day: 'numeric',
			month: 'short',
			hour: '2-digit',
			minute: '2-digit'
		});

	const s = $derived(agent.status);
	const m = $derived(s?.setup.machine);
	// Every kind runs on the processor; these need a model or the sandbox and are not
	// the GPU's.
	const cpuKinds = ['pi', 'pt', 'nn', 'tt', 'sw', 'pytest', 'program'];
</script>

<header class="head">
	<h1>Компютърът</h1>
	<p class="muted">Какво има този компютър и какво от това дава на Рояк.</p>
</header>

{#if agent.offline && !s}
	<Offline />
{:else if s && m}
	<dl class="facts">
		<div>
			<dt>Процесор</dt>
			<dd>{m.cpu ?? 'неизвестен'}</dd>
		</div>
		<div>
			<dt>Ядра</dt>
			<dd class="tnum">
				{m.cores}{#if s.setup.threads !== m.cores}<span class="muted">
						· изчислява с {s.setup.threads}</span
					>{/if}
			</dd>
		</div>
		<div>
			<dt>Памет</dt>
			<dd class="tnum">{m.memory_bytes ? memory(m.memory_bytes) : 'неизвестна'}</dd>
		</div>
		<div>
			<dt>Система</dt>
			<dd>{m.os ?? 'неизвестна'} <span class="muted">· {m.arch}</span></dd>
		</div>
		<div>
			<dt>Видеокарта</dt>
			<dd>
				{#if s.setup.gpu}{s.setup.gpu}{:else}<span class="muted"
						>не се използва: изчислява само с процесора</span
					>{/if}
			</dd>
		</div>
		<div>
			<dt>Езиков модел</dt>
			<dd>
				{#if s.setup.model}<span class="mono small">{s.setup.model}</span>{:else}<span
						class="muted">няма</span
					>{/if}
			</dd>
		</div>
	</dl>

	<section class="kinds" aria-labelledby="kinds-h">
		<h2 id="kinds-h">Какво изчислява</h2>
		<p class="muted small">
			Видеокартата поема видовете, които минават проверката ѝ при старта; останалите изчислява
			процесорът.
		</p>
		<ul>
			{#each cpuKinds as k (k)}
				{@const gpu = s.setup.gpu_templates.includes(k)}
				<li>
					<Icon name={kindIcon(k)} size={18} />
					<span>{kindName(k)}</span>
					<span class="where" class:gpu>{gpu ? 'видеокарта' : 'процесор'}</span>
				</li>
			{/each}
			{#if s.setup.model}
				<li>
					<Icon name="code" size={18} /><span>{kindName('code')}</span>
					<span class="where gpu">модел</span>
				</li>
			{/if}
		</ul>
	</section>

	<section class="heal" aria-labelledby="heal-h">
		<h2 id="heal-h">Самопоправяне</h2>
		<p class="muted small">
			Агентът проверява компютъра всяка минута и поправя това, което познава. За останалото пита
			езиков модел, своя или на друг компютър от мрежата, който избира само от безопасен списък.
		</p>
		{#if incidents === null}
			<p class="muted small">Зареждане…</p>
		{:else if incidents.length === 0}
			<p class="calm small"><Icon name="check" size={16} /> Не са открити проблеми.</p>
		{:else}
			<ul class="incidents">
				{#each incidents.slice(0, 8) as i (i.id)}
					<li>
						<span class="mark" class:ok={i.healed}>
							<Icon name={i.healed ? 'check' : 'alert'} size={16} />
						</span>
						<div class="what">
							<div>
								<strong>{checkLabel(i.check)}</strong>
								<span class="muted">
									· {i.actions.map(actionLabel).join(', ') || 'без действие'} · {byLabel(i.by)}
								</span>
							</div>
							{#if i.explanation}<div>
								{i.explanation} <span class="muted small">(обяснение на модела)</span>
							</div>{/if}
							<div class="detail">{i.symptom}</div>
						</div>
						<span class="when small muted tnum">{when(i.at)}</span>
					</li>
				{/each}
			</ul>
		{/if}
	</section>

	<p class="privacy small muted">
		<Icon name="shield" size={16} />
		Агентът изпраща на мрежата само резултатите от изчисленията и колко време са отнели. Нищо от
		файловете ви не излиза от компютъра, а чуждият код работи в затворена среда без достъп до диска
		и мрежата.
	</p>
{/if}

<style>
	.head {
		display: grid;
		gap: 6px;
		margin-bottom: 28px;
	}

	.facts {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 0 40px;
		margin: 0 0 40px;
	}

	.facts div {
		display: grid;
		grid-template-columns: 120px 1fr;
		gap: 16px;
		padding: 12px 0;
		border-bottom: 1px solid var(--border);
	}

	dt {
		color: var(--muted);
		font-size: var(--ui-small);
		padding-top: 1px;
	}

	dd {
		margin: 0;
		font-weight: 500;
	}

	.kinds {
		display: grid;
		gap: 8px;
		margin-bottom: 36px;
	}

	ul {
		list-style: none;
		padding: 0;
		margin: 8px 0 0;
		display: grid;
		grid-template-columns: repeat(2, 1fr);
		gap: 0 40px;
	}

	li {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 9px 0;
		border-bottom: 1px solid var(--border);
	}

	li :global(svg) {
		color: var(--faint);
	}

	.where {
		margin-left: auto;
		font-size: var(--ui-small);
		color: var(--muted);
	}

	.where.gpu {
		color: var(--brand-ink);
		font-weight: 560;
	}

	.heal {
		display: grid;
		gap: 8px;
		margin-bottom: 36px;
	}

	.calm {
		display: flex;
		align-items: center;
		gap: 8px;
		color: var(--brand-ink);
		margin: 4px 0 0;
	}

	.incidents {
		grid-template-columns: 1fr;
	}

	.incidents li {
		align-items: flex-start;
		gap: 12px;
		padding: 12px 0;
	}

	.mark {
		flex: none;
		display: grid;
		place-items: center;
		width: 26px;
		height: 26px;
		border-radius: 50%;
		background: var(--bad-soft);
	}

	.mark :global(svg) {
		color: var(--bad);
	}

	.mark.ok {
		background: color-mix(in oklab, var(--brand) 16%, transparent);
	}

	.mark.ok :global(svg) {
		color: var(--brand-ink);
	}

	.what {
		display: grid;
		gap: 3px;
		min-width: 0;
	}

	.detail {
		font-family: var(--font-mono);
		font-size: 12px;
		color: var(--faint);
		overflow-wrap: anywhere;
	}

	.when {
		margin-left: auto;
		white-space: nowrap;
	}

	.privacy {
		display: flex;
		gap: 10px;
		max-width: 70ch;
	}

	.privacy :global(svg) {
		flex: none;
		margin-top: 2px;
	}
</style>
