<script lang="ts">
	// A recording into text (spec 0043): a file or a recording made here, its language, one
	// button. It is opened and cut in the browser at once, so its length and the time it
	// will take are said before anything is sent.
	import { onDestroy } from 'svelte';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import ReadyNote from '#lib/console/ReadyNote.svelte';
	import StartFrame from '#lib/console/StartFrame.svelte';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import { clock, LANGUAGE_TEXT, MAX_TERMS, uploadRecording } from '#lib/console/speech.ts';
	import { cut, decodeFile, decodeUlaw, SAMPLE_RATE } from '#lib/speech.ts';
	import { asrCatalogText, asrCheckUrl } from '#lib/templates.ts';
	import { NOT_ASKED } from '#lib/privacy.ts';
	import Agreed from '#lib/ui/Agreed.svelte';
	import FilePick from '#lib/ui/FilePick.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { AsrCatalog } from '#lib/protocol/AsrCatalog.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);
	const model = (JSON.parse(asrCatalogText) as AsrCatalog).models.find((m) => !m.test)!;

	let language = $state('bg');
	let name = $state('');
	let terms = $state('');
	let samples = $state.raw<Float32Array | null>(null);
	const parts = $derived(samples ? cut(samples).length : 0);
	let step = $state<string | null>(null);
	let problem = $state<string | null>(null);

	async function open(file: File) {
		samples = null;
		problem = null;
		name = file.name.slice(0, 80);
		step = 'Записът се отваря…';
		try {
			samples = await decodeFile(file);
			if (cut(samples).length === 0) {
				samples = null;
				problem = 'В записа няма звук.';
			}
		} catch {
			problem = 'Браузърът не може да отвори този файл. Опитайте с MP3, M4A, WAV или MP4.';
		} finally {
			step = null;
		}
	}

	// One read sentence, the same the devices check their hearing with (spec 0036).
	async function example() {
		problem = null;
		step = 'Примерът се отваря…';
		try {
			const res = await fetch(asrCheckUrl);
			if (!res.ok) throw new Error();
			samples = decodeUlaw(new Uint8Array(await res.arrayBuffer()));
			name = 'Примерен запис';
			language = 'bg';
		} catch {
			problem = 'Примерът не се отвори. Проверете интернета и опитайте пак.';
		} finally {
			step = null;
		}
	}

	// A recording made here: the microphone is let go as soon as it stops.
	let recorder = $state.raw<MediaRecorder | null>(null);
	let since = 0;
	let recorded = $state(0);
	let ticking: ReturnType<typeof setInterval> | undefined;
	async function record() {
		problem = null;
		let stream: MediaStream;
		try {
			stream = await navigator.mediaDevices.getUserMedia({ audio: true });
		} catch {
			problem =
				'Браузърът няма достъп до микрофона. Разрешете го и опитайте пак, или изберете файл.';
			return;
		}
		const pieces: Blob[] = [];
		const r = new MediaRecorder(stream);
		r.ondataavailable = (e) => pieces.push(e.data);
		r.onstop = () => {
			clearInterval(ticking);
			for (const t of stream.getTracks()) t.stop();
			recorder = null;
			const now = new Date().toLocaleString('bg-BG', { dateStyle: 'short', timeStyle: 'short' });
			void open(new File(pieces, `Запис ${now}`, { type: r.mimeType }));
		};
		since = Date.now();
		recorded = 0;
		ticking = setInterval(() => (recorded = Date.now() - since), 500);
		r.start(1000);
		recorder = r;
	}
	onDestroy(() => {
		clearInterval(ticking);
		if (recorder) {
			recorder.onstop = null;
			for (const t of recorder.stream.getTracks()) t.stop();
		}
	});

	// The example is one sentence read for everybody's use.
	const isExample = $derived(name === 'Примерен запис');
	let agreed = $state(false);
	let single = $state(false);
	async function make() {
		if (!samples) throw new Error('Изберете запис.');
		if (!agreed && !isExample) throw new Error(NOT_ASKED);
		try {
			step = 'Записът се качва…';
			const chunks = await uploadRecording(id, samples, (share) => {
				step = `Записът се качва: ${Math.round(100 * share)} %`;
			});
			return {
				template: 'asr',
				params: {
					model: model.id,
					language,
					chunks,
					name,
					...(terms.trim() ? { terms: terms.trim() } : {})
				},
				...(single ? { quorum: 1 } : {})
			};
		} finally {
			step = null;
		}
	}
</script>

{#if network.view?.public}
	<div class="card">
		<h2>Записът иска своя мрежа</h2>
		<p class="muted">
			Записите са лични, затова се превръщат в текст само от вашите компютри, не в общата мрежа.
			Своя мрежа се създава за минута: само име.
		</p>
		<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a query is added -->
		<a class="button" href={`${resolve('/app')}?all`}>Към моите мрежи</a>
	</div>
{:else}
	<StartFrame
		title="Превърни запис в текст"
		lead="Урок, среща или разговор до 3 часа става текст с времена и субтитри. Записът стига само до компютрите на тази мрежа и се изтрива, щом текстът е готов."
		icon="mic"
		button="Превърни в текст"
		result="transcript"
		disabled={!samples || recorder !== null}
		{make}
	>
		<div class="source">
			<label>
				Запис (звук или видео)
				<FilePick
					accept="audio/*,video/mp4,video/webm"
					disabled={recorder !== null || step !== null}
					data-testid="recording"
					onchange={(e) => {
						const f = e.currentTarget.files?.[0];
						if (f) void open(f);
					}}
				/>
			</label>
			<span class="muted">или</span>
			{#if recorder}
				<button type="button" onclick={() => recorder?.stop()} data-testid="record-stop">
					<Icon name="pause" size={16} /> Спри записа ({clock(recorded)})
				</button>
			{:else}
				<button type="button" class="secondary" disabled={step !== null} onclick={record}>
					<Icon name="mic" size={16} /> Запиши сега
				</button>
				<button
					type="button"
					class="secondary"
					disabled={step !== null}
					onclick={example}
					data-testid="example"
				>
					Опитай с пример
				</button>
			{/if}
		</div>
		{#if samples}
			<p data-testid="recording-length">
				<strong>{name}</strong> · {clock((samples.length / SAMPLE_RATE) * 1000)}
			</p>
		{/if}
		{#if isExample && samples}
			<p class="muted small">
				Едно прочетено изречение от набора
				<a href="https://huggingface.co/datasets/google/fleurs" rel="external">FLEURS</a> (CC BY 4.0).
			</p>
		{/if}
		{#if step}<p class="notice" role="status">{step}</p>{/if}
		{#if problem}<p class="notice bad" role="alert">{problem}</p>{/if}
		<label class="language">
			На какъв език се говори?
			<select bind:value={language}>
				{#each Object.entries(LANGUAGE_TEXT) as [code, text] (code)}
					<option value={code}>{text}</option>
				{/each}
			</select>
		</label>
		<label class="terms">
			Имена и термини, които се чуват в записа (по желание)
			<input
				bind:value={terms}
				maxlength={MAX_TERMS}
				placeholder="Менделеев, валентност, Стара Загора"
				data-testid="terms"
			/>
			<span class="muted small">
				Така излизат изписани вярно. Само такива, които наистина се чуват: чуждите пречат.
			</span>
		</label>
		<ReadyNote
			bind:single
			template="asr"
			model={model.id}
			{parts}
			which="Трябва компютър с видеокарта и отворена страница на Рояк в Chrome или Edge. Телефон не може."
		/>
		<p class="muted small">
			На български една на девет думи излиза грешна: прегледайте текста, преди да го използвате.
		</p>
		{#if !isExample}<Agreed bind:checked={agreed} />{/if}
	</StartFrame>
{/if}

<style>
	.source {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-3);
		align-items: end;
	}
	.source label {
		flex: 1 1 260px;
		min-width: 0;
	}
	.source button {
		margin-bottom: 6px;
	}
	.source > span {
		padding-bottom: 14px;
	}
	.terms {
		justify-self: stretch;
	}
	.language {
		max-width: 320px;
	}
	p {
		margin: 0;
		overflow-wrap: anywhere;
	}
	.small {
		font-size: var(--text-sm);
	}
</style>
