<script lang="ts">
	import FilePick from '#lib/ui/FilePick.svelte';
	// Many texts through a language model (spec 0043): what to do with them, the texts, one
	// button.
	import ReadyNote from '#lib/console/ReadyNote.svelte';
	import StartFrame from '#lib/console/StartFrame.svelte';
	import { EXAMPLE_TEXTS, pieces, splitTexts, takeTexts, TEXT_TASKS } from '#lib/console/texts.ts';
	import { page } from '$app/state';
	import { api } from '#lib/api.ts';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import { flags } from '#lib/flags.svelte.ts';
	import { aiCatalogText, codeCatalogText } from '#lib/templates.ts';
	import type { AiCatalog } from '#lib/protocol/AiCatalog.ts';
	import type { CodeCatalog } from '#lib/protocol/CodeCatalog.ts';
	import type { Ready } from '#lib/protocol/Ready.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);
	// The larger model runs on computers with the app (spec 0067), in a network of one's own.
	const largeModel = (JSON.parse(codeCatalogText) as CodeCatalog).models[0].id;
	let chosen = $state<'large' | 'small' | null>(null);
	let largeIsThere = $state(false);
	const large = $derived(!network.view?.public && (chosen ? chosen === 'large' : largeIsThere));
	$effect(() => {
		// Asked once: the choice does not jump under a person's hand.
		void api<Ready>(
			`/api/networks/${id}/ready?template=chat&model=${encodeURIComponent(largeModel)}`
		).then(
			(r) => (largeIsThere = r.able > 0),
			() => {}
		);
	});

	// The browser's model for Bulgarian (spec 0017): the catalog's largest.
	const size = (m: AiCatalog['models'][number]) => m.files.reduce((n, f) => n + f.size, 0);
	const model = (JSON.parse(aiCatalogText) as AiCatalog).models
		.filter((m) => !m.test)
		.sort((a, b) => size(b) - size(a))[0];

	let own = $state('');
	const brought = takeTexts();
	let pasted = $state(brought.join('\n\n'));
	// A transcript comes to be summarised; else the first task the model there is can do.
	let taskId = $state(brought.length ? TEXT_TASKS[0].id : null);
	const task = $derived(
		TEXT_TASKS.find((t) => (taskId ? t.id === taskId : large || !t.largeOnly))!
	);
	let files = $state<{ name: string; text: string }[]>([]);
	let problem = $state<string | null>(null);

	const texts = $derived([...files.map((f) => f.text), ...splitTexts(pasted)]);
	const prompts = $derived(texts.flatMap((t) => pieces(t, task.piece)));

	async function pick(list: FileList | null) {
		problem = null;
		const read = await Promise.all(
			[...(list ?? [])].map(async (f) => ({ name: f.name, text: (await f.text()).trim() }))
		);
		// A Word file or a picture read as text is full of characters no text has.
		const bad = read.filter((f) => !f.text || f.text.includes('\0') || f.text.includes('\uFFFD'));
		if (bad.length > 0) {
			problem = `Не е обикновен текст: ${bad.map((f) => f.name).join(', ')}. Копирайте текста и го поставете в полето.`;
		}
		files = read.filter((f) => !bad.includes(f));
	}

	let single = $state(false);
	async function make() {
		if (prompts.length === 0) throw new Error('Добавете поне един текст.');
		return {
			template: large ? 'chat' : 'ai',
			params: {
				model: large ? largeModel : model.id,
				prompts,
				system: task.id === 'own' ? own.trim() : task.system,
				max_new_tokens: task.tokens
			},
			...(single && !large ? { quorum: 1 } : {})
		};
	}
	void flags.load();
</script>

<StartFrame
	title="Обработи текстове с ИИ"
	lead="Едно и също нещо с много текстове наведнъж: обобщение, превод, поправка. Текстовете стигат само до компютрите на мрежата, не до чужда фирма."
	icon="chip"
	button="Обработи текстовете"
	result="answers"
	disabled={prompts.length === 0 || !flags.on('ai_jobs') || (task.largeOnly && !large)}
	{make}
>
	{#if !flags.on('ai_jobs')}
		<p class="notice">Задачите с изкуствен интелект са изключени на този сървър.</p>
	{/if}
	<div class="segmented tasks" role="group" aria-label="Какво да се направи">
		{#each TEXT_TASKS as t (t.id)}
			<button type="button" aria-pressed={task.id === t.id} onclick={() => (taskId = t.id)}>
				{t.name}
			</button>
		{/each}
	</div>
	{#if task.id === 'own'}
		<label>
			Какво да се направи с всеки текст?
			<input
				bind:value={own}
				required
				maxlength="1000"
				placeholder="Напиши три въпроса за проверка върху текста"
			/>
		</label>
	{/if}
	<label>
		Текстове, с празен ред между два
		<textarea rows="8" bind:value={pasted} maxlength="400000" data-testid="texts"></textarea>
	</label>
	<div class="row">
		<button
			type="button"
			class="secondary sm"
			onclick={() => (pasted = EXAMPLE_TEXTS)}
			data-testid="example"
		>
			Опитай с пример
		</button>
		<label class="files">
			<span>или текстови файлове (.txt)</span>
			<FilePick
				multiple
				accept=".txt,.md,text/plain"
				onchange={(e) => void pick(e.currentTarget.files)}
			/>
		</label>
	</div>
	{#if problem}<p class="notice bad" role="alert">{problem}</p>{/if}
	{#if texts.length > 0}
		<p class="muted" data-testid="count">
			{texts.length === 1 ? '1 текст' : `${texts.length} текста`}{prompts.length > texts.length
				? `, разделени на ${prompts.length} части, защото моделът чете по малко наведнъж`
				: ''}.
		</p>
	{/if}
	{#if !network.view?.public}
		<fieldset>
			<legend>Кой модел?</legend>
			<label class="choice">
				<input
					type="radio"
					name="model"
					checked={large}
					onchange={() => (chosen = 'large')}
					data-testid="model-large"
				/>
				<span>
					<strong>Големият</strong>
					<span class="muted">на компютър с приложението на Рояк; по-добър на български</span>
				</span>
			</label>
			<label class="choice">
				<input
					type="radio"
					name="model"
					checked={!large}
					onchange={() => (chosen = 'small')}
					data-testid="model-small"
				/>
				<span>
					<strong>Малкият</strong>
					<span class="muted">в браузъра, без инсталиране; на български греши често</span>
				</span>
			</label>
		</fieldset>
	{/if}
	{#if task.largeOnly && !large}
		<p class="notice" data-testid="large-only">
			{network.view?.public
				? 'Това го може само големият модел, а той работи в собствена мрежа.'
				: 'Това го може само големият модел: малкият преписва текста, вместо да го направи.'}
		</p>
	{:else if large}
		<ReadyNote
			template="chat"
			model={largeModel}
			parts={prompts.length}
			which="Трябва компютър с приложението на Рояк и големия модел. Браузър и телефон не могат."
		/>
	{:else}
		<ReadyNote
			bind:single
			template="ai"
			model={model.id}
			parts={prompts.length}
			which="Трябва компютър с видеокарта и отворена страница на Рояк в Chrome или Edge. Телефон не може."
		/>
	{/if}
	<p class="muted small">
		{large
			? 'И големият модел греши, най-често в превода и в правописа: прегледайте всеки отговор, преди да го използвате.'
			: 'Моделът, който работи в браузъра, е малък. На български греши често, пропуска и понякога си измисля: прегледайте всеки отговор, преди да го използвате.'}
	</p>
</StartFrame>

<style>
	.tasks {
		justify-self: stretch;
		grid-auto-flow: row;
		grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
		border-radius: 14px;
	}
	.tasks button {
		border-radius: 11px;
		min-height: 44px;
	}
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
	.choice .muted {
		display: block;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-4);
		align-items: end;
	}
	.files {
		flex: 1 1 240px;
		min-width: 0;
	}
	p {
		margin: 0;
	}
	.small {
		font-size: var(--text-sm);
	}
</style>
