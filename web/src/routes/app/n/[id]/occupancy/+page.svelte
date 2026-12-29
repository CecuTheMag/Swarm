<script lang="ts">
	import { deviceTitle } from '#lib/device-name.ts';
	// How much the network's computers were free during the lab's opening hours, from the
	// native agents' idle telemetry (spec 0022).
	import { rail } from '#lib/ui/rail.ts';
	import { page } from '$app/state';
	import { api, failureText } from '#lib/api.ts';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import type { TelemetryReport } from '#lib/protocol/TelemetryReport.ts';
	import type { TelemetryTotals } from '#lib/protocol/TelemetryTotals.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);

	let report = $state<TelemetryReport | null>(null);
	let error = $state<string | null>(null);
	// Empty days: the server's default, the last two weeks.
	let from = $state('');
	let to = $state('');
	let openFrom = $state(8);
	let openTo = $state(15);
	let weekdays = $state(true);

	async function load() {
		error = null;
		const params: Record<string, string> = {
			open_from: String(openFrom),
			open_to: String(openTo),
			weekdays: String(weekdays),
			...(from ? { from } : {}),
			...(to ? { to } : {})
		};
		const q = new URLSearchParams(params).toString();
		try {
			report = await api<TelemetryReport>(`/api/networks/${id}/telemetry?${q}`);
			from = report.from;
			to = report.to;
		} catch (e) {
			error = failureText(e);
		}
	}
	$effect(() => {
		void id;
		void load();
	});

	const hours = (minutes: number) =>
		(minutes / 60).toLocaleString('bg-BG', { maximumFractionDigits: 1 });
	const share = (part: number, t: TelemetryTotals) =>
		t.on === 0 ? '—' : `${Math.round((100 * part) / t.on)}\u00a0%`;
	const idle = (t: TelemetryTotals) =>
		t.idle_share === null ? '—' : `${Math.round(t.idle_share * 100)}\u00a0%`;
</script>

<svelte:head>
	<title>Заетост · {network.name} · Рояк</title>
</svelte:head>

{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

<section class="card">
	<h2>Колко са свободни компютрите</h2>
	<p class="muted lead">
		Агентът, инсталиран с данни за натоварването, отбелязва всяка минута дали някой работи на
		компютъра. <strong>Свободна</strong> е минута, в която никой не е ползвал мишката или
		клавиатурата за зададените минути и другите програми заемат под 10 % от процесора.
		<strong>Делът свободно време</strong> е свободните минути спрямо минутите, в които компютърът е бил
		включен, в часовете на кабинета. Изпращат се само тези бройки: никакви програми, прозорци или натиснати
		клавиши.
	</p>
	<form
		class="filters"
		onsubmit={(e) => {
			e.preventDefault();
			void load();
		}}
	>
		<label>От <input type="date" bind:value={from} /></label>
		<label>До <input type="date" bind:value={to} /></label>
		<label>
			Часове от <input type="number" min="0" max="23" bind:value={openFrom} class="hour" />
		</label>
		<label>до <input type="number" min="1" max="24" bind:value={openTo} class="hour" /></label>
		<label class="check"><input type="checkbox" bind:checked={weekdays} /> само делнични дни</label>
		<button type="submit" class="sm">Покажи</button>
	</form>
</section>

{#if report === null}
	<p class="muted">Зареждане…</p>
{:else if report.devices.length === 0}
	<section class="card">
		<p class="muted" data-testid="no-telemetry">
			Още няма данни за тези дни и часове. На всеки компютър от кабинета агентът се инсталира с
			<code>swarm-agent install --join {network.view?.join_code ?? 'КОД'} --telemetry</code>.
		</p>
	</section>
{:else}
	<section class="card total" data-testid="telemetry-total">
		<div class="big">{idle(report.total)}</div>
		<div>
			свободно от {hours(report.total.on)} ч включени компютри, {report.weekdays
				? 'в делнични дни'
				: 'всички дни'}
			{report.open_from}:00–{report.open_to}:00 ({report.timezone})
			<div class="muted">
				ползвани {share(report.total.in_use, report.total)} · Рояк е изчислявал
				{hours(report.total.computing)} ч.
			</div>
		</div>
	</section>
	<section class="card">
		<div class="table-wrap" use:rail>
			<table>
				<thead>
					<tr>
						<th>Устройство</th>
						<th class="num">Включено (ч)</th>
						<th class="num">Свободно</th>
						<th class="num">Ползвано</th>
						<th class="num">Изчислявал (ч)</th>
					</tr>
				</thead>
				<tbody>
					{#each report.devices as d (d.device_id)}
						<tr data-testid="telemetry-row">
							<td>{deviceTitle(d) ?? `Устройство …${d.device_id.slice(-6)}`}</td>
							<td class="num">{hours(d.totals.on)}</td>
							<td class="num">{idle(d.totals)}</td>
							<td class="num">{share(d.totals.in_use, d.totals)}</td>
							<td class="num">{hours(d.totals.computing)}</td>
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
	.filters {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		gap: var(--s-3);
		margin-top: var(--s-3);
	}
	.filters label {
		display: grid;
		gap: var(--s-1);
	}
	.filters .check {
		display: flex;
		align-items: center;
		gap: var(--s-2);
	}
	.hour {
		width: 5em;
	}
	.total {
		display: flex;
		align-items: center;
		gap: var(--s-4);
	}
	.big {
		white-space: nowrap;
		font-size: 2.5rem;
		font-weight: 700;
		font-variant-numeric: tabular-nums;
	}
	.num {
		text-align: right;
		font-variant-numeric: tabular-nums;
	}
</style>
