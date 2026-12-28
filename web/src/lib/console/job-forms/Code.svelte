<script lang="ts">
	import FilePick from '#lib/ui/FilePick.svelte';
	import { modelName } from '#lib/model-name.ts';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import { EXAMPLE_TEXT as codeExample, parseCodeTasks } from '#lib/console/code.ts';
	import type { CodeCatalog } from '#lib/protocol/CodeCatalog.ts';
	import { codeCatalogText } from '#lib/templates.ts';

	const network = useNetwork();

	// Code written by a language model on installed agents, then checked with hidden
	// tests (spec 0025).
	const codeModels = (JSON.parse(codeCatalogText) as CodeCatalog).models;
	let codeModel = $state(codeModels[0]?.id ?? '');
	let codeRounds = $state(4);
	let codeSource = $state<'text' | 'file'>('text');
	let codeText = $state('');
	let codeFile = $state<File | null>(null);
	const gb = (m: (typeof codeModels)[number]) =>
		(m.files.reduce((sum, f) => sum + f.size, 0) / 1e9).toFixed(0);

	/** The body of a code job, from the form. */
	export async function job() {
		const tasks = parseCodeTasks(
			codeSource === 'text' ? codeText : ((await codeFile?.text()) ?? '')
		);
		if (tasks.length === 0) throw new Error('Добавете поне една задача.');
		return {
			template: 'code',
			params: { model: codeModel, tasks, rounds: codeRounds },
			...(network.view?.public ? {} : { quorum: 2 })
		};
	}
</script>

<p class="muted">
	Езиков модел пише решение на всяка задача на Python. Пише го инсталирана програма Рояк, която има
	модела: тя пуска видимите тестове и поправя кода, докато минат. После две други програми
	проверяват решението и със скритите тестове, които пишещата не вижда. Решена е задачата, чиито
	тестове минават при проверката.
</p>
<div class="fields">
	<label>
		Модел
		<select bind:value={codeModel} data-testid="code-model">
			{#each codeModels as m (m.id)}
				<option value={m.id}>{modelName(m.name)} · {gb(m)} GB · {m.license}</option>
			{/each}
		</select>
	</label>
	<label>
		Опити на задача
		<select bind:value={codeRounds}>
			{#each [1, 2, 4, 6, 8] as n (n)}
				<option value={n}>{n}</option>
			{/each}
		</select>
	</label>
</div>
<div class="segmented stack-sm" role="group" aria-label="Откъде са задачите">
	<button type="button" aria-pressed={codeSource === 'text'} onclick={() => (codeSource = 'text')}>
		Въвеждане
	</button>
	<button type="button" aria-pressed={codeSource === 'file'} onclick={() => (codeSource = 'file')}>
		От файл
	</button>
</div>
{#if codeSource === 'text'}
	<label>
		Задачи (JSON Lines: по една на ред, с полета „id“, „statement“, „visible“ и „hidden“)
		<textarea
			rows="6"
			bind:value={codeText}
			spellcheck="false"
			class="mono"
			data-testid="code-tasks"
			placeholder={codeExample.split('\n')[0]}></textarea>
	</label>
	<button
		type="button"
		class="ghost sm"
		onclick={() => (codeText = codeExample)}
		data-testid="code-example"
	>
		Попълни пример с три задачи
	</button>
{:else}
	<label>
		Файл със задачите (JSON Lines или JSON, до 500 задачи)
		<FilePick
			accept=".jsonl,.json,.txt"
			onchange={(e) => (codeFile = e.currentTarget.files?.[0] ?? null)}
		/>
	</label>
{/if}
