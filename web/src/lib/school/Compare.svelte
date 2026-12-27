<script lang="ts">
	// The school's own timetable beside the one shown (spec 0061), read and counted here.
	import { failureText } from '#lib/api.ts';
	import { saveFile } from '#lib/files/save.ts';
	import { XLSX_TYPE } from '#lib/files/xlsx.ts';
	import type { TtCost } from '#lib/protocol/TtCost.ts';
	import type { TtSchool } from '#lib/protocol/TtSchool.ts';
	import { compared, comparisonXlsx, readTimetable, SCORE, timetableForm } from './compare.ts';

	let {
		school,
		ours,
		scorer
	}: {
		school: TtSchool;
		/** The cost of the timetable shown. */
		ours: TtCost;
		/** Counts a timetable of this school as the coordinator does. */
		scorer: () => Promise<(slots: number[]) => TtCost>;
	} = $props();

	const SHOWN = 10;
	let theirs = $state<TtCost | null>(null);
	let errors = $state<string[]>([]);
	const lines = $derived(theirs ? compared(theirs, ours) : []);

	async function pick(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file) return;
		theirs = null;
		errors = [];
		try {
			const read = await readTimetable(new Uint8Array(await file.arrayBuffer()), school);
			if ('errors' in read) errors = read.errors;
			else theirs = (await scorer())(read.slots);
		} catch (e) {
			errors = [failureText(e)];
		} finally {
			input.value = '';
		}
	}
	const form = () =>
		saveFile(`Досегашно разписание ${school.name}.xlsx`, XLSX_TYPE, timetableForm(school));
	const download = () =>
		saveFile(
			`Сравнение ${school.name}.xlsx`,
			XLSX_TYPE,
			comparisonXlsx(school.name, new Date().toLocaleDateString('bg-BG'), theirs!, ours)
		);
</script>

<section class="card" data-testid="compare">
	<h2>Сравни с досегашното разписание</h2>
	<p class="muted">
		По-добро ли е от това, по което работите сега? Изтеглете таблицата, попълнете в нея сегашното си
		разписание и я изберете тук. Двете се броят по едни и същи правила. Файлът остава на вашия
		компютър.
	</p>
	<div class="actions">
		<button type="button" class="secondary" onclick={form} data-testid="compare-form">
			Изтегли таблица за попълване
		</button>
		<label class="button file">
			Избери попълнената таблица
			<input
				type="file"
				accept=".xlsx,.xls,.csv,text/csv"
				data-testid="compare-file"
				onchange={pick}
			/>
		</label>
	</div>
	{#if errors.length > 0}
		<div class="notice bad" role="alert" data-testid="compare-errors">
			<p>Разписанието във файла не съвпада с учебния план. Поправете това и опитайте пак:</p>
			<ul>
				{#each errors.slice(0, SHOWN) as e, i (i)}<li>{e}</li>{/each}
			</ul>
			{#if errors.length > SHOWN}<p>…и още {errors.length - SHOWN}.</p>{/if}
		</div>
	{/if}
	{#if theirs}
		<div class="table-wrap" role="status">
			<table data-testid="comparison">
				<thead>
					<tr>
						<th scope="col">Колко пъти</th><th scope="col">Досегашното</th><th scope="col">
							Новото
						</th>
					</tr>
				</thead>
				<tbody>
					{#each lines as l (l.label)}
						<tr>
							<th scope="row">{l.label}</th>
							<td class:bad={l.hard && l.theirs > 0}>{l.theirs}</td>
							<td class:bad={l.hard && l.ours > 0}>{l.ours}</td>
						</tr>
					{/each}
					<tr class="total" data-testid="comparison-score">
						<th scope="row">{SCORE}</th>
						<td>{theirs.soft}</td>
						<td>{ours.soft}</td>
					</tr>
				</tbody>
			</table>
		</div>
		<p class="muted small">
			Сравняват се само правилата, въведени тук. Ако досегашното разписание пази желание, което не
			сте въвели, таблицата не го знае.
		</p>
		<button type="button" class="secondary sm" onclick={download} data-testid="compare-save">
			Изтегли сравнението за Excel
		</button>
	{/if}
</section>

<style>
	h2 {
		font-size: var(--text-lg);
		margin: 0 0 var(--s-3);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-3);
		align-items: center;
	}
	.file {
		position: relative;
		cursor: pointer;
	}
	.file input {
		position: absolute;
		inset: 0;
		width: 100%;
		opacity: 0;
		cursor: pointer;
	}
	.file:focus-within {
		outline: 2px solid var(--brand);
		outline-offset: 2px;
	}
	.table-wrap,
	.notice {
		margin-top: var(--s-4);
	}
	tbody th {
		font-weight: 400;
		text-align: left;
	}
	td {
		font-variant-numeric: tabular-nums;
	}
	.total th,
	.total td {
		font-weight: 600;
	}
</style>
