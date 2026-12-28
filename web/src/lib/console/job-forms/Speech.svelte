<script lang="ts">
	import { NOT_ASKED } from '#lib/privacy.ts';
	import Agreed from '#lib/ui/Agreed.svelte';
	import FilePick from '#lib/ui/FilePick.svelte';
	import { untrack } from 'svelte';
	import { page } from '$app/state';
	import { asrCatalogText } from '#lib/templates.ts';
	import { clock, LANGUAGE_TEXT, MAX_TERMS, uploadRecording } from '#lib/console/speech.ts';
	import { decodeFile, SAMPLE_RATE } from '#lib/speech.ts';
	import type { AsrCatalog } from '#lib/protocol/AsrCatalog.ts';

	const id = $derived(page.params.id!);

	// Speech to text (spec 0036): the browser decodes the recording, cuts it in pauses and
	// uploads the pieces; the network's computers transcribe them.
	const asrModels = $derived(
		(JSON.parse(asrCatalogText) as AsrCatalog).models.filter(
			(m) => !m.test || page.url.searchParams.has('test-models')
		)
	);
	let asrModel = $state('');
	const asrChosen = $derived(asrModels.find((m) => m.id === asrModel) ?? asrModels[0]);
	$effect(() => {
		if (!asrModels.some((m) => m.id === untrack(() => asrModel))) asrModel = asrModels[0]?.id ?? '';
	});
	let asrLanguage = $state('bg');
	let asrTerms = $state('');
	let asrFile = $state<File | null>(null);
	let asrAgreed = $state(false);
	/** What is being done with the recording before the job starts. */
	let asrStep = $state<string | null>(null);

	export async function job() {
		if (!asrFile) throw new Error('Изберете запис.');
		if (!asrAgreed) throw new Error(NOT_ASKED);
		try {
			asrStep = 'Записът се отваря…';
			let samples: Float32Array;
			try {
				samples = await decodeFile(asrFile);
			} catch {
				throw new Error('Браузърът не може да отвори този файл. Опитайте с MP3, M4A, WAV или MP4.');
			}
			const length = clock((samples.length / SAMPLE_RATE) * 1000);
			asrStep = `Записът (${length}) се качва…`;
			const chunks = await uploadRecording(id, samples, (share) => {
				asrStep = `Записът (${length}) се качва: ${Math.round(100 * share)} %`;
			});
			if (chunks.length === 0) throw new Error('В записа няма звук.');
			const name = asrFile.name.slice(0, 80);
			return {
				template: 'asr',
				params: {
					model: asrChosen.id,
					language: asrLanguage,
					chunks,
					name,
					...(asrTerms.trim() ? { terms: asrTerms.trim() } : {})
				},
				quorum
			};
		} finally {
			asrStep = null;
		}
	}
	let quorum = $state(2);
</script>

<p class="muted">
	Записът на урок или разговор става текст. Браузърът го реже в паузите на части до 28 секунди и
	всеки компютър с видеокарта превръща в текст някои от тях. Записът стига само до компютрите на
	тази мрежа и се изтрива от сървъра, щом текстът е готов.
</p>
<div class="fields">
	<label>
		Език на записа
		<select bind:value={asrLanguage} data-testid="asr-language">
			{#each Object.entries(LANGUAGE_TEXT) as [code, name] (code)}
				<option value={code}>{name}</option>
			{/each}
		</select>
	</label>
	<label>
		Модел
		<select bind:value={asrModel} data-testid="asr-model">
			{#each asrModels as m (m.id)}
				<option value={m.id}>
					{m.name} ({Math.round(m.files.reduce((n, f) => n + f.size, 0) / 1e6)} MB{m.test
						? ', само за тестове'
						: ''})
				</option>
			{/each}
		</select>
	</label>
	<label>
		Проверка
		<select bind:value={quorum} data-testid="asr-quorum">
			<option value={1}>1 препис (вярвам на устройствата)</option>
			<option value={2}>2 еднакви преписа</option>
			<option value={3}>3 еднакви преписа</option>
		</select>
	</label>
</div>
<label>
	Запис (звук или видео, до 3 часа)
	<FilePick
		accept="audio/*,video/mp4,video/webm"
		required
		data-testid="asr-file"
		onchange={(e) => (asrFile = e.currentTarget.files?.[0] ?? null)}
	/>
</label>
<label>
	Имена и термини, които се чуват в записа (по желание)
	<input
		bind:value={asrTerms}
		maxlength={MAX_TERMS}
		placeholder="Менделеев, валентност, Стара Загора"
		data-testid="asr-terms"
	/>
</label>
<Agreed bind:checked={asrAgreed} />
<p class="muted small">
	Устройствата изтеглят модела веднъж и го пазят. Лиценз: {asrChosen?.licence}. На български моделът
	греши около една на девет думи: прегледайте текста, преди да го използвате.
</p>
{#if asrStep}<p class="notice" role="status">{asrStep}</p>{/if}
