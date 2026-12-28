<script lang="ts">
	import FilePick from '#lib/ui/FilePick.svelte';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api } from '#lib/api.ts';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import type { TtSchool } from '#lib/protocol/TtSchool.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);

	// A school timetable (spec 0013): many searches, the best one wins.
	let ttSource = $state<'example' | 'file'>('example');
	let ttClasses = $state(20);
	let ttFile = $state<File | null>(null);
	let ttEffort = $state<'quick' | 'normal' | 'deep'>('normal');
	let ttSearches = $state(32);
	const SEED = 42;
	const TT_ITERATIONS = { quick: 500_000, normal: 2_000_000, deep: 8_000_000 };

	/** The body of a timetable job, from the form. */
	export async function job() {
		const school: TtSchool =
			ttSource === 'example'
				? await api<TtSchool>(`/api/timetables/example?classes=${ttClasses}&seed=${SEED}`)
				: (JSON.parse((await ttFile?.text()) ?? 'null') as TtSchool);
		if (!school) throw new Error('Изберете файл с данните на училището.');
		return {
			template: 'tt',
			params: { school, searches: ttSearches, iterations: TT_ITERATIONS[ttEffort], seed: SEED },
			...(network.view?.public ? {} : { quorum })
		};
	}
	let quorum = $state(2);
</script>

<p class="muted">
	Седмичното разписание на училище: без застъпвания и прозорци за учениците, с възможно най-малко
	прозорци за учителите. Всяко устройство търси от различно начало; печели най-доброто, а сървърът
	проверява оценката на всяко.
</p>
<div class="segmented stack-sm" role="group" aria-label="Данни">
	<button
		type="button"
		aria-pressed={ttSource === 'example'}
		onclick={() => (ttSource = 'example')}
	>
		Примерно училище
	</button>
	<button
		type="button"
		aria-pressed={ttSource === 'file'}
		onclick={() => (ttSource = 'file')}
		data-testid="tt-file-mode"
	>
		Данни от файл
	</button>
</div>
{#if ttSource === 'example'}
	<label>
		Паралелки
		<select bind:value={ttClasses} data-testid="tt-classes">
			{#each [5, 10, 20, 30, 40, 60] as n (n)}
				<option value={n}>{n} (гимназия, 8.–12. клас)</option>
			{/each}
		</select>
	</label>
{:else}
	<label>
		Файл с училището (JSON)
		<FilePick
			accept=".json,application/json"
			required
			data-testid="tt-file"
			onchange={(e) => (ttFile = e.currentTarget.files?.[0] ?? null)}
		/>
	</label>
{/if}
<p class="muted">
	Своето училище въведете или внесете от таблица в раздел
	<a href={resolve('/app/n/[id]/schools', { id })}>„Училища“</a> и търсете разписание оттам.
</p>
<div class="segmented stack-sm" role="group" aria-label="Колко да се търси">
	<button
		type="button"
		aria-pressed={ttEffort === 'quick'}
		onclick={() => (ttEffort = 'quick')}
		data-testid="tt-quick"
	>
		Бързо
	</button>
	<button type="button" aria-pressed={ttEffort === 'normal'} onclick={() => (ttEffort = 'normal')}>
		Нормално
	</button>
	<button type="button" aria-pressed={ttEffort === 'deep'} onclick={() => (ttEffort = 'deep')}>
		Задълбочено
	</button>
</div>
<div class="fields">
	<label>
		Търсения <input
			type="number"
			min="1"
			max="500"
			bind:value={ttSearches}
			data-testid="tt-searches"
		/>
	</label>
	{#if !network.view?.public}
		<label>
			Проверка
			<select bind:value={quorum} data-testid="tt-quorum">
				<option value={1}>1 резултат (вярвам на устройствата)</option>
				<option value={2}>2 съвпадащи резултата</option>
				<option value={3}>3 съвпадащи резултата</option>
			</select>
		</label>
	{/if}
</div>
