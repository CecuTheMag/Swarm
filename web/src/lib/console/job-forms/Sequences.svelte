<script lang="ts">
	import FilePick from '#lib/ui/FilePick.svelte';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import { parseQueries } from '#lib/sw.ts';

	const network = useNetwork();

	// A sequence search (spec 0024): queries against a database, every pair aligned.
	let swAlphabet = $state<'protein' | 'dna'>('protein');
	let swSource = $state<'text' | 'file'>('text');
	let swText = $state('');
	let swQueryFile = $state<File | null>(null);
	let swDatabase = $state<File | null>(null);
	let swTop = $state(10);
	// The beginning of human haemoglobin's alpha chain, as an example of the format.
	const swExample = '>моят белтък\nMVLSPADKTNVKAAWGKVGAHAGEYGAEALERMFLSFPTTKTYFPHF';

	/** The body of a sequence search, from the form. */
	export async function job() {
		const queries = parseQueries(
			swSource === 'text' ? swText : ((await swQueryFile?.text()) ?? '')
		);
		if (queries.length === 0) throw new Error('Въведете поне една последователност за търсене.');
		if (!swDatabase) throw new Error('Изберете файл с базата (FASTA).');
		if (swDatabase.size > 16 * 1024 * 1024) throw new Error('Базата е по-голяма от 16 MB.');
		return {
			template: 'sw',
			params: { alphabet: swAlphabet, queries, database: await swDatabase.text(), top: swTop },
			...(network.view?.public ? {} : { quorum: 2 })
		};
	}
</script>

<p class="muted">
	Търси в база от известни гени или белтъци тези, които най-много приличат на вашите, и показва как
	се подреждат една спрямо друга (точният алгоритъм на Смит и Уотърман). Всяко устройство сравнява
	част от базата; две устройства проверяват всяка част, а сървърът пресмята наново най-доброто
	съвпадение.
</p>
<div class="segmented stack-sm" role="group" aria-label="Вид последователности">
	<button
		type="button"
		aria-pressed={swAlphabet === 'protein'}
		onclick={() => (swAlphabet = 'protein')}
		data-testid="sw-protein"
	>
		Белтъци
	</button>
	<button
		type="button"
		aria-pressed={swAlphabet === 'dna'}
		onclick={() => (swAlphabet = 'dna')}
		data-testid="sw-dna"
	>
		ДНК
	</button>
</div>
<div class="segmented stack-sm" role="group" aria-label="Какво се търси">
	<button type="button" aria-pressed={swSource === 'text'} onclick={() => (swSource = 'text')}>
		Въвеждане
	</button>
	<button type="button" aria-pressed={swSource === 'file'} onclick={() => (swSource = 'file')}>
		От файл
	</button>
</div>
{#if swSource === 'text'}
	<label>
		Какво да се търси (FASTA: ред „>име“, после буквите; до 100 последователности)
		<textarea
			rows="5"
			bind:value={swText}
			spellcheck="false"
			class="mono"
			data-testid="sw-queries"
			placeholder={swExample}></textarea>
	</label>
{:else}
	<label>
		Файл с последователностите за търсене (FASTA)
		<FilePick
			accept=".fasta,.fa,.faa,.fna,.txt"
			onchange={(e) => (swQueryFile = e.currentTarget.files?.[0] ?? null)}
		/>
	</label>
{/if}
<label>
	База, в която се търси (FASTA, до 16 MB)
	<FilePick
		accept=".fasta,.fa,.faa,.fna,.txt"
		required
		data-testid="sw-database"
		onchange={(e) => (swDatabase = e.currentTarget.files?.[0] ?? null)}
	/>
</label>
<label>
	Попадения за всяка
	<select bind:value={swTop}>
		{#each [5, 10, 20, 50] as n (n)}
			<option value={n}>{n}</option>
		{/each}
	</select>
</label>
