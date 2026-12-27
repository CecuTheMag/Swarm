<script lang="ts">
	// Which protein is this (spec 0064): a ready question or letters of one's own, against a
	// set of proteins the site carries.
	import { onMount } from 'svelte';
	import { failureText } from '#lib/api.ts';
	import ReadyNote from '#lib/console/ReadyNote.svelte';
	import StartFrame from '#lib/console/StartFrame.svelte';
	import {
		letters,
		loadSet,
		MAX_LETTERS,
		ownLetters,
		QUESTIONS,
		SETS,
		type SetId
	} from '#lib/proteins/questions.ts';

	let picked = $state(QUESTIONS[0].id);
	const question = $derived(QUESTIONS.find((q) => q.id === picked));
	let own = $state('');
	let ownSet = $state<SetId>('human');
	const set = $derived(question?.set ?? ownSet);

	// The questions' proteins are all in the small set.
	let animals = $state<string | null>(null);
	let error = $state<string | null>(null);
	onMount(async () => {
		try {
			animals = await loadSet('animals');
		} catch (e) {
			error = failureText(e);
		}
	});
	const asked = $derived(
		question
			? animals === null
				? { problem: null }
				: { letters: letters(question, animals) }
			: ownLetters(own)
	);

	let single = $state(false);
	async function make() {
		if (!('letters' in asked))
			throw new Error(asked.problem ?? 'Изчакайте белтъците да се заредят.');
		return {
			template: 'sw',
			params: {
				alphabet: 'protein',
				queries: [{ name: question?.label ?? 'Моят белтък', sequence: asked.letters }],
				database: await loadSet(set),
				top: question?.top ?? 20
			},
			...(single ? { quorum: 1 } : {})
		};
	}
</script>

<StartFrame
	title="Познай белтъка"
	lead="Белтъците са дълги думи от двайсет букви. Устройствата сравняват един от тях с хиляди други и намират на кой прилича най-много."
	icon="dna"
	button="Търси"
	result="alignment"
	disabled={!('letters' in asked)}
	{make}
>
	<fieldset>
		<legend>Какво търсим?</legend>
		{#each QUESTIONS as q (q.id)}
			<label class="choice">
				<input
					type="radio"
					name="question"
					value={q.id}
					bind:group={picked}
					data-testid="question-{q.id}"
				/>
				<span>
					<strong>{q.name}</strong>
					<span class="muted text">{q.text}</span>
				</span>
			</label>
		{/each}
		<label class="choice">
			<input
				type="radio"
				name="question"
				value="own"
				bind:group={picked}
				data-testid="question-own"
			/>
			<span>
				<strong>Мой белтък</strong>
				<span class="muted text">Поставяте буквите и избирате къде да се търси.</span>
			</span>
		</label>
	</fieldset>

	{#if question}
		{#if 'letters' in asked && asked.letters}
			<div>
				<p class="small muted">Буквите, които се търсят ({asked.letters.length}):</p>
				<p class="letters" data-testid="letters">
					{asked.letters}
				</p>
			</div>
		{/if}
	{:else}
		<label>
			Буквите на белтъка
			<textarea
				rows="5"
				bind:value={own}
				maxlength={MAX_LETTERS * 2}
				spellcheck="false"
				placeholder="MVHLTPEEKSAVTALWGKVNVDEVGGEALGRLLVVYPWTQRFF"
				data-testid="own-letters"></textarea>
		</label>
		{#if own.trim() !== '' && 'problem' in asked && asked.problem}
			<p class="notice bad" role="alert" data-testid="letters-problem">{asked.problem}</p>
		{/if}
		<label>
			Къде да се търси
			<select bind:value={ownSet} data-testid="own-set">
				<option value="human">{SETS.human.name}</option>
				<option value="animals">{SETS.animals.name}</option>
			</select>
		</label>
	{/if}
	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

	<p class="muted small" data-testid="set">
		Търси се в „{SETS[set].name}“: {SETS[set].proteins.toLocaleString('bg-BG')} белтъка, {SETS[
			set
		].letters.toLocaleString('bg-BG')} букви.
		{#if set === 'human'}При пускане се изпращат около 13 MB.{/if}
		Данните са от
		<a href="https://www.uniprot.org" target="_blank" rel="noopener">UniProt</a>, издание 2026_04, с
		лиценз
		<a href="https://creativecommons.org/licenses/by/4.0/" target="_blank" rel="noopener">
			CC BY 4.0
		</a>. За учене е, не е медицинско изследване.
	</p>

	<ReadyNote
		bind:single
		template="sw"
		which="Белтъци може да сравнява всеки компютър или телефон с отворена страница на Рояк."
	/>
</StartFrame>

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
	.text {
		display: block;
	}
	p {
		margin: 0;
	}
	.small {
		font-size: var(--text-sm);
	}
	.letters,
	textarea {
		font-family: var(--font-mono);
		font-size: var(--text-sm);
		overflow-wrap: anywhere;
	}
</style>
