<script lang="ts">
	import Chart from '../lib/ui/Chart.svelte';
	import Offline from './Offline.svelte';
	import { agent } from '../lib/agent.svelte';
	import { type Bar, acceptedShare, duration, num, series } from '../lib/view';

	let span = $state<'day' | 'month'>('day');
	let measure = $state<'units' | 'time'>('units');

	const bars = $derived(
		agent.activity
			? span === 'day'
				? series(agent.activity, 24, 3600)
				: series(agent.activity, 30, 86_400)
			: []
	);
	const sum = $derived(
		bars.reduce(
			(t, b) => ({
				units: t.units + b.counts.units,
				accepted: t.accepted + b.counts.accepted,
				compute_ms: t.compute_ms + b.counts.compute_ms
			}),
			{ units: 0, accepted: 0, compute_ms: 0 }
		)
	);
	const total = $derived(agent.activity?.total);
	const since = $derived(
		agent.activity?.since
			? new Date(agent.activity.since * 1000).toLocaleDateString('bg-BG', {
					day: 'numeric',
					month: 'long'
				})
			: null
	);

	const value = (b: Bar) => (measure === 'units' ? b.counts.units : b.counts.compute_ms / 60_000);
	const format = (v: number) => (measure === 'units' ? num(v) : duration(v * 60_000));
	const label = (b: Bar) => {
		const d = new Date(b.at * 1000);
		return span === 'day'
			? `${d.toLocaleTimeString('bg-BG', { hour: '2-digit', minute: '2-digit' })} – ${new Date((b.at + 3600) * 1000).toLocaleTimeString('bg-BG', { hour: '2-digit', minute: '2-digit' })}`
			: d.toLocaleDateString('bg-BG', { weekday: 'short', day: 'numeric', month: 'short' });
	};
	const tick = (b: Bar, i: number) => {
		const d = new Date(b.at * 1000);
		if (span === 'day') return d.getHours() % 6 === 0 ? `${d.getHours()}:00` : null;
		return (29 - i) % 7 === 0
			? d.toLocaleDateString('bg-BG', { day: 'numeric', month: 'short' })
			: null;
	};
</script>

<header class="head">
	<h1>Активност</h1>
	<div class="filters">
		<div class="segmented" role="radiogroup" aria-label="Период">
			<button role="radio" aria-checked={span === 'day'} onclick={() => (span = 'day')}
				>24 часа</button
			>
			<button role="radio" aria-checked={span === 'month'} onclick={() => (span = 'month')}
				>30 дни</button
			>
		</div>
		<div class="segmented" role="radiogroup" aria-label="Мярка">
			<button role="radio" aria-checked={measure === 'units'} onclick={() => (measure = 'units')}
				>Части</button
			>
			<button role="radio" aria-checked={measure === 'time'} onclick={() => (measure = 'time')}
				>Време</button
			>
		</div>
	</div>
</header>

{#if agent.offline && !agent.activity}
	<Offline />
{:else if agent.activity}
	<p class="lead">
		{#if sum.units}
			За {span === 'day' ? 'последните 24 часа' : 'последните 30 дни'}:
			<b class="tnum">{num(sum.units)}</b>
			{sum.units === 1 ? 'част' : 'части'}, <b class="tnum">{duration(sum.compute_ms)}</b> изчисления,
			<b class="tnum">{acceptedShare(sum)} %</b> приети.
		{:else}
			За {span === 'day' ? 'последните 24 часа' : 'последните 30 дни'} компютърът не е изчислявал.
			Изчислява, когато е свободен, ако не сте избрали „Винаги“ в Настройки.
		{/if}
	</p>

	<Chart {bars} {value} {format} {label} {tick} />

	{#if total && total.units}
		<dl class="totals">
			<div>
				<dt>Общо части</dt>
				<dd class="tnum">{num(total.units)}</dd>
			</div>
			<div>
				<dt>Приети</dt>
				<dd class="tnum">{acceptedShare(total)} %</dd>
			</div>
			<div>
				<dt>Време за изчисления</dt>
				<dd class="tnum">{duration(total.compute_ms)}</dd>
			</div>
			<div>
				<dt>От</dt>
				<dd>{since}</dd>
			</div>
		</dl>
	{/if}
{:else}
	<div class="skeleton" aria-busy="true"></div>
{/if}

<style>
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		flex-wrap: wrap;
		margin-bottom: 28px;
	}

	.filters {
		display: flex;
		gap: 10px;
	}

	.lead {
		font-size: 1.0625rem;
		margin-bottom: 28px;
		max-width: 64ch;
		text-wrap: pretty;
	}

	.lead b {
		font-weight: 640;
	}

	.totals {
		display: grid;
		grid-template-columns: repeat(4, auto);
		justify-content: start;
		gap: 0 48px;
		margin: 32px 0 0;
		padding-top: 20px;
		border-top: 1px solid var(--border);
	}

	dt {
		font-size: var(--ui-small);
		color: var(--muted);
	}

	dd {
		margin: 2px 0 0;
		font-size: 1.0625rem;
		font-weight: 600;
	}

	.skeleton {
		height: 260px;
		border-radius: var(--radius);
		background: var(--fill);
	}
</style>
