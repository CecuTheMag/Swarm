<script lang="ts">
	import Icon from '$web/lib/ui/Icon.svelte';
	import { deviceTitle } from '$web/lib/device-name';
	import Cell from '../lib/ui/Cell.svelte';
	import Offline from './Offline.svelte';
	import { agent } from '../lib/agent.svelte';
	import {
		acceptedShare,
		describe,
		duration,
		kindIcon,
		kindName,
		num,
		today,
		when
	} from '../lib/view';

	const POWERS = [25, 50, 75, 100];
	const s = $derived(agent.status);
	const d = $derived(s ? describe(s) : null);
	const day = $derived(agent.activity ? today(agent.activity) : null);
	const share = $derived(day ? acceptedShare(day) : null);
	const capped = $derived(s && s.network_power < s.power ? s.network_power : null);
</script>

<header class="head">
	<h1>Преглед</h1>
</header>

{#if agent.offline}
	<Offline />
{:else if s && d}
	<section class="now" aria-label="Сега">
		<Cell tone={d.tone} power={capped ?? s.power} />
		<div class="state">
			<h2 class="title {d.tone}">{d.title}</h2>
			{#if d.detail}<p class="detail">{d.detail}</p>{/if}
			{#if deviceTitle(s)}
				<p class="detail">В мрежата този компютър е „{deviceTitle(s)}“.</p>
			{/if}

			<div class="controls">
				<button
					class={s.paused_here ? 'lg' : 'lg secondary'}
					onclick={() => agent.setPaused(!s.paused_here)}
				>
					<Icon name={s.paused_here ? 'power' : 'pause'} size={18} />
					{s.paused_here ? 'Продължи' : 'Пауза'}
				</button>

				<div class="power">
					<span class="label" id="power-label">Мощност</span>
					<div class="segmented" role="radiogroup" aria-labelledby="power-label">
						{#each POWERS as p (p)}
							<button
								role="radio"
								aria-checked={s.power === p}
								onclick={() => agent.setPower(p)}>{p} %</button
							>
						{/each}
					</div>
				</div>
			</div>
			<p class="hint small muted">
				{#if capped}
					Мрежата ограничава до {capped} % от времето.
				{:else}
					Дял от времето, в който изчислява. Останалото време процесорът почива.
				{/if}
			</p>
		</div>
	</section>

	{#if agent.error}
		<p class="notice bad" role="alert">
			<Icon name="alert" size={18} />Не успя: {agent.error}
		</p>
	{/if}

	<section class="today" aria-label="Днес">
		{#if day && day.units > 0}
			<p class="sentence">
				Днес компютърът ви изчисли <b class="tnum">{num(day.units)}</b>
				{day.units === 1 ? 'част' : 'части'} за <b class="tnum">{duration(day.compute_ms)}</b
				>{#if share !== null}; <b class="tnum">{share} %</b> от тях са приети{/if}.
			</p>
		{:else}
			<p class="sentence quiet">Днес още няма изчислени части.</p>
		{/if}
	</section>

	<section class="recent" aria-labelledby="recent-h">
		<h2 id="recent-h">Последни части</h2>
		{#if s.recent.length}
			<table>
				<thead>
					<tr>
						<th>Вид</th>
						<th class="num">Кога</th>
						<th class="num">Време</th>
						<th class="num">Проверка</th>
					</tr>
				</thead>
				<tbody>
					{#each s.recent.slice(0, 12) as u (u.at_ms + u.template)}
						<tr>
							<td
								><span class="kind"
									><Icon name={kindIcon(u.template)} size={16} />{kindName(u.template)}</span
								></td
							>
							<td class="num tnum">{when(u.at_ms)}</td>
							<td class="num tnum">{duration(u.compute_ms)}</td>
							<td class="num">
								{#if u.accepted}
									<span class="verdict ok"><Icon name="check" size={14} />приета</span>
								{:else}
									<span class="verdict">не е приета</span>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		{:else}
			<p class="empty muted">
				Тук ще видите всяка част, която компютърът изчисли, и дали проверката я е приела.
				Първите идват до минута, след като компютърът е свободен.
			</p>
		{/if}
	</section>
{/if}

<style>
	.head {
		margin-bottom: 28px;
	}

	.now {
		display: flex;
		align-items: center;
		gap: 44px;
		padding: 8px 0 32px;
	}

	.state {
		display: grid;
		gap: 10px;
		min-width: 0;
	}

	.title {
		font-size: 2rem;
		letter-spacing: -0.035em;
		line-height: 1.1;
	}

	.title.computing {
		color: var(--brand-ink);
	}

	.detail {
		color: var(--muted);
		max-width: 46ch;
		text-wrap: pretty;
	}

	.controls {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 20px 28px;
		margin-top: 14px;
	}

	.controls > button {
		min-width: 148px;
	}

	.power {
		display: flex;
		align-items: center;
		gap: 12px;
	}

	.label {
		font-size: var(--ui-small);
		font-weight: 560;
		color: var(--muted);
	}

	.hint {
		max-width: 52ch;
	}

	.notice {
		margin-bottom: 20px;
	}

	.today {
		padding: 20px 0;
		border-block: 1px solid var(--border);
		margin-bottom: 36px;
	}

	.sentence {
		font-size: 1.1875rem;
		line-height: 1.5;
		letter-spacing: -0.01em;
		text-wrap: pretty;
	}

	.sentence b {
		font-weight: 640;
	}

	.sentence.quiet {
		color: var(--muted);
	}

	.recent h2 {
		margin-bottom: 12px;
	}

	table {
		width: 100%;
		border-collapse: collapse;
		font-size: var(--ui-body);
	}

	th {
		text-align: left;
		font-size: var(--ui-small);
		font-weight: 560;
		color: var(--faint);
		padding: 0 0 8px;
		border-bottom: 1px solid var(--border);
		font-family: var(--font);
		letter-spacing: 0;
		text-transform: none;
	}

	td {
		padding: 9px 0;
		border-bottom: 1px solid var(--border);
	}

	tbody tr:last-child td {
		border-bottom: 0;
	}

	.num {
		text-align: right;
	}

	.kind {
		display: inline-flex;
		align-items: center;
		gap: 10px;
	}

	.kind :global(svg) {
		color: var(--faint);
	}

	.verdict {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		font-size: var(--ui-small);
		color: var(--muted);
	}

	.verdict.ok {
		color: var(--ok);
	}

	.empty {
		max-width: 60ch;
		padding: 18px 0;
	}
</style>
