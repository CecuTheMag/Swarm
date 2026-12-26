<script lang="ts">
	// A school's timetable in two steps (spec 0043): whose, and one button.
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText } from '#lib/api.ts';
	import ReadyNote from '#lib/console/ReadyNote.svelte';
	import StartFrame from '#lib/console/StartFrame.svelte';
	import type { SchoolRecord } from '#lib/protocol/SchoolRecord.ts';
	import type { SchoolSummary } from '#lib/protocol/SchoolSummary.ts';
	import type { TtSchool } from '#lib/protocol/TtSchool.ts';

	const id = $derived(page.params.id!);
	// The full form's „нормално“ search.
	const SEARCHES = 32;
	const ITERATIONS = 2_000_000;
	const SAMPLE = 'sample';

	let schools = $state<SchoolSummary[] | null>(null);
	let picked = $state(SAMPLE);
	let error = $state<string | null>(null);
	$effect(() => {
		api<SchoolSummary[]>(`/api/networks/${id}/schools`).then(
			(s) => {
				schools = s;
				if (s.length > 0) picked = s[0].id;
			},
			(e) => {
				schools = [];
				error = failureText(e);
			}
		);
	});

	let single = $state(false);
	async function make() {
		const school =
			picked === SAMPLE
				? await api<TtSchool>('/api/timetables/example?classes=20&seed=42')
				: (await api<SchoolRecord>(`/api/networks/${id}/schools/${picked}`)).school;
		return {
			template: 'tt',
			params: { school, searches: SEARCHES, iterations: ITERATIONS, seed: Date.now() % 1_000_000 },
			...(single ? { quorum: 1 } : {})
		};
	}
</script>

<StartFrame
	title="Направи разписание"
	lead="Компютрите търсят заедно разписание без съвпадения и с малко прозорци. После го поправяте на ръка, печатате или сваляте за Excel."
	icon="school"
	button="Направи разписанието"
	result="timetable"
	disabled={schools === null}
	{make}
>
	<fieldset>
		<legend>За кое училище?</legend>
		{#each schools ?? [] as s (s.id)}
			<label class="choice">
				<input type="radio" name="school" value={s.id} bind:group={picked} />
				<span><strong>{s.name}</strong></span>
			</label>
		{/each}
		<label class="choice">
			<input type="radio" name="school" value={SAMPLE} bind:group={picked} data-testid="sample" />
			<span>
				<strong>Примерно училище</strong>
				<span class="muted">20 паралелки с измислени имена, за да видите как става</span>
			</span>
		</label>
	</fieldset>
	<p>
		<a href={resolve('/app/n/[id]/schools', { id })} data-testid="add-school">
			Добави своето училище
		</a>
		<span class="muted">от таблица с учителите, паралелките и часовете, или на ръка</span>
	</p>
	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
	<ReadyNote
		bind:single
		template="tt"
		iterations={ITERATIONS}
		parts={SEARCHES}
		which="Разписание може да търси всеки компютър или телефон с отворена страница на Рояк."
	/>
</StartFrame>

<style>
	fieldset {
		display: grid;
		gap: var(--s-2);
		border: 0;
		margin: 0;
		padding: 0;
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
	.choice strong,
	.choice .muted {
		display: block;
		overflow-wrap: anywhere;
	}
	p {
		margin: 0;
	}
</style>
