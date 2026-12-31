<script lang="ts">
	// The same calculation with many settings (spec 0063): an experiment, a table, one button.
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import {
		EXPERIMENTS,
		fill,
		heading,
		MAX_ROWS,
		problems,
		readRows,
		rowText,
		tableXlsx,
		type Experiment
	} from '#lib/experiments/experiments.ts';
	import { program } from '#lib/experiments/module.ts';
	import { toBase64 } from '#lib/bytes.ts';
	import ReadyNote from '#lib/console/ReadyNote.svelte';
	import StartFrame from '#lib/console/StartFrame.svelte';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import { saveFile } from '#lib/files/save.ts';
	import { XLSX_TYPE } from '#lib/files/xlsx.ts';
	import FilePick from '#lib/ui/FilePick.svelte';
	import { rail } from '#lib/ui/rail.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);

	/** Rows shown for changing by hand; a longer table is work for Excel. */
	const SHOWN = 50;

	let picked = $state(EXPERIMENTS[0].id);
	const experiment = $derived(EXPERIMENTS.find((e) => e.id === picked)!);
	let rows = $state(fill(EXPERIMENTS[0], EXPERIMENTS[0].series));
	let series = $state({ ...EXPERIMENTS[0].series });
	let errors = $state<string[]>([]);

	function choose(e: Experiment) {
		series = { ...e.series };
		rows = fill(e, e.series);
		errors = [];
	}
	const wrong = $derived(problems(experiment, rows));
	const wrongRows = $derived(new Set(wrong.map((w) => w.row - 1)));

	function fillIn() {
		errors = [];
		const { from, to, count } = series;
		if (![from, to, count].every((v) => typeof v === 'number' && Number.isFinite(v))) {
			errors = ['Напишете от колко, до колко и на колко реда.'];
			return;
		}
		// The other settings are as in the first row, where a person has set them.
		rows = fill(experiment, series, rows[0]);
	}
	function add() {
		rows.push([...(rows.at(-1) ?? experiment.settings.map((s) => String(s.start)))]);
	}
	async function read(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file) return;
		const found = await readRows(experiment, new Uint8Array(await file.arrayBuffer()));
		// The same file, corrected, can be chosen again.
		input.value = '';
		if ('errors' in found) errors = found.errors;
		else {
			errors = [];
			rows = found.rows;
		}
	}

	let single = $state(false);
	async function make() {
		const encoder = new TextEncoder();
		const inputs = rows.map((r) => toBase64(encoder.encode(rowText(experiment, r))));
		return {
			template: 'program',
			params: { program: await program(id), inputs },
			...(single ? { quorum: 1 } : {})
		};
	}
</script>

{#if network.view?.public}
	<div class="card own">
		<h2>Опитът иска своя мрежа</h2>
		<p class="muted">
			В общата мрежа всяка програма минава през преглед. В своя мрежа опитът тръгва веднага. Създава
			се за минута: само име.
		</p>
		<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a query is added -->
		<a class="button" href={`${resolve('/app')}?all`}>Към моите мрежи</a>
	</div>
{:else}
	<StartFrame
		title="Опит с много настройки"
		lead="Едно и също изчисление много пъти, всеки път с други числа. Компютрите си поделят редовете, а вие виждате какво се променя."
		icon="atom"
		button="Пусни опита"
		result="experiment"
		disabled={rows.length === 0 || wrong.length > 0}
		{make}
	>
		<fieldset>
			<legend>Кой опит?</legend>
			{#each EXPERIMENTS as e (e.id)}
				<label class="choice">
					<input
						type="radio"
						name="experiment"
						value={e.id}
						bind:group={picked}
						onchange={() => choose(e)}
						data-testid="experiment-{e.id}"
					/>
					<span>
						<strong>{e.name}</strong> <span class="badge">{e.subject}</span>
						<span class="muted text">{e.text}</span>
					</span>
				</label>
			{/each}
		</fieldset>

		<fieldset class="series">
			<legend>Какво се променя?</legend>
			<label>
				Настройка
				<select bind:value={series.setting} data-testid="series-setting">
					{#each experiment.settings as s, i (s.key)}<option value={i}>{heading(s)}</option>{/each}
				</select>
			</label>
			<label>
				От <input type="number" step="any" bind:value={series.from} data-testid="series-from" />
			</label>
			<label>
				До <input type="number" step="any" bind:value={series.to} data-testid="series-to" />
			</label>
			<label>
				Редове
				<input
					type="number"
					min="1"
					max={MAX_ROWS}
					bind:value={series.count}
					data-testid="series-count"
				/>
			</label>
			<button type="button" class="secondary" onclick={fillIn} data-testid="series-fill">
				Попълни редица
			</button>
		</fieldset>

		<section aria-labelledby="settings-title">
			<h3 id="settings-title">
				Настройки: <span data-testid="row-count">{rows.length}</span> реда
			</h3>
			<p class="muted small">
				Всеки ред е едно пускане. Другите настройки в редицата са като в първия ред.
			</p>
			<div class="table-wrap" use:rail>
				<table data-testid="settings">
					<thead>
						<tr>
							<th scope="col">Ред</th>
							{#each experiment.settings as s (s.key)}
								<th scope="col">
									{heading(s)}
									<span class="muted small">
										{s.min.toLocaleString('bg-BG')} – {s.max.toLocaleString('bg-BG')}
									</span>
								</th>
							{/each}
							<th scope="col"><span class="visually-hidden">Действия</span></th>
						</tr>
					</thead>
					<tbody>
						{#each rows.slice(0, SHOWN) as row, r (r)}
							<tr class:wrong={wrongRows.has(r)} data-testid="setting-row">
								<th scope="row">{r + 1}</th>
								{#each experiment.settings as s, i (s.key)}
									<td>
										<input
											inputmode="decimal"
											aria-label="{s.label}, ред {r + 1}"
											aria-invalid={wrongRows.has(r)}
											bind:value={row[i]}
										/>
									</td>
								{/each}
								<td>
									<button
										type="button"
										class="ghost sm"
										aria-label="Махни ред {r + 1}"
										onclick={() => rows.splice(r, 1)}
									>
										Махни
									</button>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
			{#if rows.length > SHOWN}
				<p class="muted small">
					Показани са първите {SHOWN} реда. Останалите се променят най-лесно в Excel.
				</p>
			{/if}
			{#if wrong.length > 0}
				<div class="notice bad" role="alert" data-testid="wrong-rows">
					{#each wrong.slice(0, 5) as w (w.row)}<div>Ред {w.row}: {w.why}.</div>{/each}
					{#if wrong.length > 5}<div>И още {wrong.length - 5} реда.</div>{/if}
				</div>
			{/if}
			<div class="tools">
				<button type="button" class="secondary" disabled={rows.length >= MAX_ROWS} onclick={add}>
					Добави ред
				</button>
				<button
					type="button"
					class="secondary"
					data-testid="table-excel"
					onclick={() =>
						saveFile(`${experiment.name}.xlsx`, XLSX_TYPE, tableXlsx(experiment, rows))}
				>
					Изтегли за Excel
				</button>
			</div>
			<label class="file">
				Попълнена таблица от Excel
				<FilePick accept=".xlsx,.csv" onchange={read} data-testid="table-file" />
			</label>
			{#if errors.length > 0}
				<div class="notice bad" role="alert" data-testid="table-errors">
					{#each errors.slice(0, 8) as e, i (i)}<div>{e}</div>{/each}
					{#if errors.length > 8}<div>И още {errors.length - 8}.</div>{/if}
				</div>
			{/if}
		</section>

		<ReadyNote
			bind:single
			template="program"
			parts={rows.length}
			which="Опити може да смята всеки компютър или телефон с отворена страница на Рояк."
		/>
	</StartFrame>
{/if}

<style>
	fieldset {
		display: grid;
		gap: var(--s-2);
		border: 0;
		margin: 0;
		padding: 0;
		min-width: 0;
	}
	legend {
		padding: 0;
		margin-bottom: var(--s-2);
		font-weight: 600;
	}
	.choice {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: var(--s-3);
		align-items: center;
		min-height: 44px;
		padding: var(--s-3) var(--s-4);
		border: 1px solid var(--border-strong);
		border-radius: var(--radius);
		cursor: pointer;
	}
	.choice:has(:checked) {
		border-color: var(--brand);
		background: var(--brand-soft);
	}
	.choice .text {
		display: block;
	}
	.series {
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 150px), 1fr));
		align-items: end;
	}
	.series label:first-of-type {
		grid-column: 1 / -1;
	}
	section {
		display: grid;
		gap: var(--s-3);
		min-width: 0;
	}
	h3,
	p {
		margin: 0;
	}
	.small {
		font-size: var(--text-sm);
	}
	/* In capitals m would be M and nm NM: other units. */
	th {
		text-transform: none;
	}
	thead th .small {
		display: block;
		font-weight: 400;
		white-space: nowrap;
	}
	td input {
		width: 100%;
		min-width: 92px;
	}
	.wrong th {
		color: var(--bad);
	}
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-2);
	}
</style>
