<script lang="ts">
	import FilePick from '#lib/ui/FilePick.svelte';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import { EXAMPLE_TEXT as pyExample, parseTasks } from '#lib/console/pytest.ts';

	const network = useNetwork();

	// Python tests (spec 0025): each task's solution against its tests, in the sandbox of
	// two installed agents.
	let pySource = $state<'text' | 'file'>('text');
	let pyText = $state('');
	let pyFile = $state<File | null>(null);

	/** The body of a Python test job, from the form. */
	export async function job() {
		const tasks = parseTasks(pySource === 'text' ? pyText : ((await pyFile?.text()) ?? ''));
		if (tasks.length === 0) throw new Error('Добавете поне една задача.');
		return {
			template: 'pytest',
			params: { tasks },
			...(network.view?.public ? {} : { quorum: 2 })
		};
	}
</script>

<p class="muted">
	Проверява решения на Python срещу техните тестове. Всяка задача се пуска в затворена среда (Python
	в WebAssembly, без мрежа и без достъп до файловете на компютъра) на две инсталирани програми Рояк,
	които трябва да получат един и същ резултат. Браузърите и сървърът не изпълняват този код.
</p>
<div class="segmented stack-sm" role="group" aria-label="Откъде са задачите">
	<button type="button" aria-pressed={pySource === 'text'} onclick={() => (pySource = 'text')}>
		Въвеждане
	</button>
	<button type="button" aria-pressed={pySource === 'file'} onclick={() => (pySource = 'file')}>
		От файл
	</button>
</div>
{#if pySource === 'text'}
	<label>
		Задачи (JSON Lines: по една на ред, с полета „id“, „solution“ и „tests“; тестовете са функции
		test_… с assert)
		<textarea
			rows="6"
			bind:value={pyText}
			spellcheck="false"
			class="mono"
			data-testid="pytest-tasks"
			placeholder={pyExample.split('\n')[0]}></textarea>
	</label>
	<button
		type="button"
		class="ghost sm"
		onclick={() => (pyText = pyExample)}
		data-testid="pytest-example"
	>
		Попълни пример с три задачи
	</button>
{:else}
	<label>
		Файл със задачите (JSON Lines или JSON, до 500 задачи)
		<FilePick
			accept=".jsonl,.json,.txt"
			onchange={(e) => (pyFile = e.currentTarget.files?.[0] ?? null)}
		/>
	</label>
{/if}
