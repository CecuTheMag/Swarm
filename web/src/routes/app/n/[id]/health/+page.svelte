<script lang="ts">
	// What the network's computers found wrong in themselves in the last day and how they
	// healed it (spec 0034): fixed rules, their own model, another computer's model.
	import { modelName } from '#lib/model-name.ts';
	import { rail } from '#lib/ui/rail.ts';
	import { page } from '$app/state';
	import { api, failureText } from '#lib/api.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { actionLabel, byLabel, checkLabel } from '#lib/console/heal.ts';
	import type { HealthReport } from '#lib/protocol/HealthReport.ts';
	import type { HealthSummary } from '#lib/protocol/HealthSummary.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);

	let report = $state<HealthReport | null>(null);
	let error = $state<string | null>(null);
	let summary = $state<HealthSummary | null>(null);
	let summarising = $state(false);
	let summaryError = $state<string | null>(null);

	async function load() {
		error = null;
		try {
			report = await api<HealthReport>(`/api/networks/${id}/health`);
		} catch (e) {
			error = failureText(e);
		}
	}
	$effect(() => {
		void id;
		void load();
		const every = setInterval(() => void load(), 30_000);
		return () => clearInterval(every);
	});

	async function summarise() {
		summarising = true;
		summaryError = null;
		try {
			summary = await api<HealthSummary>(`/api/networks/${id}/health/summary`, { body: {} });
		} catch (e) {
			summaryError = failureText(e);
		} finally {
			summarising = false;
		}
	}

	const time = (ms: number) =>
		new Date(ms).toLocaleTimeString('bg-BG', { hour: '2-digit', minute: '2-digit' });
	const seconds = (s: number) => (s < 60 ? `${s} с` : `${Math.round(s / 60)} мин`);
</script>

<svelte:head>
	<title>Здраве · {network.name} · Рояк</title>
</svelte:head>

{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

<section class="card">
	<h2>Компютрите се поправят сами</h2>
	<p class="muted lead">
		Агентът проверява компютъра всяка минута. Това, което познава, поправя с едно от няколко
		безопасни действия, които засягат само неговите файлове. Останалото описва и пита езиков модел:
		първо своя, а ако няма, модела на друг компютър от мрежата. Моделът само избира от същия списък
		и не пише команди. След всяко действие проверката се прави отново.
	</p>
</section>

{#if report === null}
	<p class="muted">Зареждане…</p>
{:else if report.incidents.length === 0}
	<section class="card">
		<p class="muted" data-testid="no-incidents">
			През последното денонощие компютрите не са открили проблеми.
		</p>
	</section>
{:else}
	<section class="card total" data-testid="health-total">
		<div class="big">{report.healed}/{report.incidents.length}</div>
		<div>
			проблема поправени за денонощието
			<div class="muted">
				{report.by_rule} с правило · {report.by_local} от собствения модел · {report.by_peer} от модела
				на друг компютър
			</div>
		</div>
		{#if can(network.view?.role ?? 'viewer', 'admin')}
			<button class="sm secondary push" onclick={summarise} disabled={summarising}>
				{summarising ? 'Моделът пише…' : 'Обобщи с модела'}
			</button>
		{/if}
	</section>

	{#if summaryError}<p class="notice bad" role="alert">{summaryError}</p>{/if}
	{#if summary}
		<section class="card summary" data-testid="health-summary">
			<p>{summary.text}</p>
			{#if summary.model}<p class="muted small">
					Написано от {modelName(summary.model)} в мрежата.
				</p>{/if}
		</section>
	{/if}

	{#if report.patterns.length > 0}
		<section class="card">
			<h2>Повтарящи се проблеми</h2>
			<ul class="patterns">
				{#each report.patterns as p (p.check + p.first_at)}
					<li data-testid="health-pattern">
						<strong>{p.devices.length} компютъра</strong> с един и същ проблем: {checkLabel(
							p.check
						)}
						<span class="muted">
							· {time(p.first_at)}–{time(p.last_at)} · поправени {p.healed} от {p.devices.length}
						</span>
						<div class="detail">{p.symptom}</div>
						<div class="muted small">{p.devices.join(', ')}</div>
					</li>
				{/each}
			</ul>
		</section>
	{/if}

	<section class="card">
		<div class="table-wrap" use:rail>
			<table>
				<thead>
					<tr>
						<th>Кога</th>
						<th>Устройство</th>
						<th>Проблем</th>
						<th>Действие</th>
						<th>Кой реши</th>
						<th class="num">За</th>
						<th>Резултат</th>
					</tr>
				</thead>
				<tbody>
					{#each report.incidents as d (d.id)}
						<tr data-testid="incident-row">
							<td class="num">{time(d.at)}</td>
							<td>{d.device_name}</td>
							<td>
								<span class="what">{checkLabel(d.check)}</span>
								{#if d.explanation}<div>
										{d.explanation} <span class="muted small">(обяснение на модела)</span>
									</div>{/if}
								<div class="detail">{d.symptom}</div>
							</td>
							<td>{d.actions.map(actionLabel).join(', ') || '—'}</td>
							<td>{byLabel(d.by)}</td>
							<td class="num">{seconds(d.seconds)}</td>
							<td>
								{#if d.healed}<span class="badge ok">поправено</span>
								{:else}<span class="badge bad">не</span>{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	</section>
{/if}

<style>
	section + section,
	p + section {
		margin-top: var(--s-4);
	}
	h2 {
		font-size: var(--text-lg);
		margin: 0 0 var(--s-2);
	}
	.lead {
		max-width: 62ch;
	}
	.total {
		display: flex;
		align-items: center;
		gap: var(--s-4);
		flex-wrap: wrap;
	}
	.push {
		margin-left: auto;
	}
	.big {
		white-space: nowrap;
		font-size: 2.5rem;
		font-weight: 700;
		font-variant-numeric: tabular-nums;
	}
	.summary p {
		margin: 0;
		max-width: 70ch;
	}
	.summary p + p {
		margin-top: var(--s-2);
	}
	.patterns {
		margin: 0;
		padding-left: var(--s-4);
		display: grid;
		gap: var(--s-2);
	}
	.small {
		font-size: var(--text-sm);
	}
	.what {
		font-weight: 600;
	}
	.detail {
		color: var(--muted);
		font-family: var(--font-mono);
		font-size: var(--text-xs);
		overflow-wrap: anywhere;
	}
	.num {
		text-align: right;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
</style>
