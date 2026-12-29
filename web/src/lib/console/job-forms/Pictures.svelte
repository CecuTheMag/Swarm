<script lang="ts">
	import { untrack } from 'svelte';
	import { page } from '$app/state';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import { imgCatalogText } from '#lib/templates.ts';
	import type { ImgCatalog } from '#lib/protocol/ImgCatalog.ts';

	const network = useNetwork();

	// Pictures (spec 0028): one prompt per picture, each drawn whole by one computer that
	// holds the image model. Test models are listed only when the address asks.
	const imgModels = $derived(
		(JSON.parse(imgCatalogText) as ImgCatalog).models.filter(
			(m) => !m.test || page.url.searchParams.has('test-models')
		)
	);
	let imgModel = $state('');
	const imgChosen = $derived(imgModels.find((m) => m.id === imgModel) ?? imgModels[0]);
	$effect(() => {
		if (!imgModels.some((m) => m.id === untrack(() => imgModel))) imgModel = imgModels[0]?.id ?? '';
	});
	let imgText = $state('');
	let imgSide = $state(0);
	let imgSeed = $state(1);
	const imgExample = 'Фар при залез, акварел\nЛисица в зимна гора, детска книжка';

	/** The body of an image job, from the form. */
	export function job() {
		if (!imgChosen)
			throw new Error('Сега няма модел за картини. Кажете на администратора на платформата.');
		const prompts = imgText
			.split('\n')
			.map((l) => l.trim())
			.filter(Boolean);
		if (prompts.length === 0) throw new Error('Опишете поне една картина.');
		return {
			template: 'img',
			params: {
				model: imgChosen.id,
				prompts,
				seed: imgSeed,
				...(imgSide ? { width: imgSide, height: imgSide } : {})
			},
			...(network.view?.public ? {} : { quorum })
		};
	}
	let quorum = $state(2);
</script>

<p class="muted">
	Модел рисува по една картина за всяко описание. Всеки компютър с модела рисува цели картини, по
	една наведнъж, и много компютри рисуват едновременно. Две картини на едно описание от различни
	видеокарти се различават в последните битове, затова се сравняват по близост.
</p>
<div class="fields">
	<label>
		Модел
		<select bind:value={imgModel} data-testid="img-model">
			{#each imgModels as m (m.id)}
				<option value={m.id}>{m.name}</option>
			{/each}
		</select>
	</label>
	<label>
		Размер
		<select bind:value={imgSide} data-testid="img-size">
			<option value={0}>
				както моделът ({imgChosen?.width}×{imgChosen?.height})
			</option>
			<option value={512}>512×512</option>
			<option value={768}>768×768</option>
			<option value={1024}>1024×1024</option>
		</select>
	</label>
	<label>
		Начално семе
		<input type="number" min="0" bind:value={imgSeed} data-testid="img-seed" />
	</label>
	{#if !network.view?.public}
		<label>
			Проверка
			<select bind:value={quorum} data-testid="img-quorum">
				<option value={1}>1 картина (вярвам на устройствата)</option>
				<option value={2}>2 близки картини</option>
				<option value={3}>3 близки картини</option>
			</select>
		</label>
	{/if}
</div>
<p class="muted small">Лиценз на модела: {imgChosen?.licence}.</p>
<label>
	Описания на картините, по едно на ред
	<textarea
		rows="6"
		bind:value={imgText}
		required
		maxlength="200000"
		placeholder={imgExample}
		data-testid="img-prompts"></textarea>
</label>
