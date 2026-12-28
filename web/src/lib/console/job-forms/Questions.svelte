<script lang="ts">
	import FilePick from '#lib/ui/FilePick.svelte';
	import { untrack } from 'svelte';
	import { page } from '$app/state';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import { parsePrompts } from '#lib/console/ai.ts';
	import { aiCatalogText } from '#lib/templates.ts';
	import type { AiCatalog } from '#lib/protocol/AiCatalog.ts';

	const network = useNetwork();

	// Questions for a language model (spec 0017): every capable device runs the whole
	// model and answers some of them. Test models are listed only when the address asks.
	const aiModels = $derived(
		(JSON.parse(aiCatalogText) as AiCatalog).models.filter(
			(m) => !m.test || page.url.searchParams.has('test-models')
		)
	);
	let aiModel = $state('');
	const aiChosen = $derived(aiModels.find((m) => m.id === aiModel) ?? aiModels[0]);
	// The choice shown is the one used: the first model until another is picked.
	$effect(() => {
		if (!aiModels.some((m) => m.id === untrack(() => aiModel))) aiModel = aiModels[0]?.id ?? '';
	});
	let aiSource = $state<'text' | 'file'>('text');
	let aiText = $state('');
	let aiFile = $state<File | null>(null);
	let aiSystem = $state('Отговаряй кратко и ясно.');
	let aiTokens = $state(128);
	const aiSize = (m: (typeof aiModels)[number]) =>
		Math.round(m.files.reduce((sum, f) => sum + f.size, 0) / 1e6);

	/** The body of a language-model job, from the form. */
	export async function job() {
		const prompts = parsePrompts(aiSource === 'text' ? aiText : ((await aiFile?.text()) ?? ''));
		if (prompts.length === 0) throw new Error('Напишете поне един въпрос.');
		return {
			template: 'ai',
			params: {
				model: aiChosen.id,
				prompts,
				...(aiSystem.trim() ? { system: aiSystem.trim() } : {}),
				max_new_tokens: aiTokens
			},
			...(network.view?.public ? {} : { quorum })
		};
	}
	let quorum = $state(2);
</script>

<p class="muted">
	Езиков модел отговаря на много въпроси наведнъж. Всеки компютър с видеокарта пуска целия модел в
	браузъра и отговаря на част от тях: нищо не излиза извън устройствата и сървъра. Телефоните и
	таблетите не участват в тези задачи: моделите са стотици MB, затова те изчисляват другите видове
	задачи.
</p>
<div class="fields">
	<label>
		Модел
		<select bind:value={aiModel} data-testid="ai-model">
			{#each aiModels as m (m.id)}
				<option value={m.id}>
					{m.name} ({aiSize(m)} MB{m.test ? ', само за тестове' : ''})
				</option>
			{/each}
		</select>
	</label>
	<label>
		Дължина на отговора
		<select bind:value={aiTokens} data-testid="ai-tokens">
			<option value={32}>кратък (до 32 токена)</option>
			<option value={128}>нормален (до 128 токена)</option>
			<option value={256}>дълъг (до 256 токена)</option>
			<option value={512}>много дълъг (до 512 токена)</option>
		</select>
	</label>
	{#if !network.view?.public}
		<label>
			Проверка
			<select bind:value={quorum} data-testid="ai-quorum">
				<option value={1}>1 отговор (вярвам на устройствата)</option>
				<option value={2}>2 еднакви отговора</option>
				<option value={3}>3 еднакви отговора</option>
			</select>
		</label>
	{/if}
</div>
<p class="muted small">
	Устройствата изтеглят модела веднъж ({aiChosen ? aiSize(aiChosen) : 0} MB) и го пазят. Лиценз:
	{aiChosen?.licence}. Малките модели си измислят факти: добри са за преразказ, редакция и превод,
	не за справки.
</p>
<label>
	Указания към модела
	<input bind:value={aiSystem} maxlength="2000" data-testid="ai-system" />
</label>
<div class="segmented stack-sm" role="group" aria-label="Въпроси">
	<button type="button" aria-pressed={aiSource === 'text'} onclick={() => (aiSource = 'text')}>
		Написани тук
	</button>
	<button
		type="button"
		aria-pressed={aiSource === 'file'}
		onclick={() => (aiSource = 'file')}
		data-testid="ai-file-mode"
	>
		От файл
	</button>
</div>
{#if aiSource === 'text'}
	<label>
		Въпроси, по един на ред
		<textarea
			rows="6"
			bind:value={aiText}
			required
			placeholder="Какво е фотосинтеза?&#10;Назови три реки в България."
			data-testid="ai-prompts"></textarea>
	</label>
{:else}
	<label>
		Файл с въпроси (по един на ред или JSON Lines с поле "prompt")
		<FilePick
			accept=".txt,.jsonl,.csv,text/plain"
			required
			data-testid="ai-file"
			onchange={(e) => (aiFile = e.currentTarget.files?.[0] ?? null)}
		/>
	</label>
{/if}
