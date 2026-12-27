<script lang="ts">
	import { NOT_ASKED } from '#lib/privacy.ts';
	import Agreed from '#lib/ui/Agreed.svelte';
	import FilePick from '#lib/ui/FilePick.svelte';
	import { untrack } from 'svelte';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { LiveDashboard } from '#lib/dashboard/live.svelte.ts';
	import { sortedJobs } from '#lib/dashboard/state.ts';
	import { api, failureText } from '#lib/api.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { consoleView } from '#lib/console/view.svelte.ts';
	import JobList from '#lib/console/JobList.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';
	import type { ProgramSummary } from '#lib/protocol/ProgramSummary.ts';
	import type { TtSchool } from '#lib/protocol/TtSchool.ts';
	import { parseQueries } from '#lib/sw.ts';
	import { EXAMPLE_TEXT as pyExample, parseTasks } from '#lib/console/pytest.ts';
	import { EXAMPLE_TEXT as codeExample, parseCodeTasks } from '#lib/console/code.ts';
	import type { CodeCatalog } from '#lib/protocol/CodeCatalog.ts';
	import { encodeArgs, parseInputs } from '#lib/console/programs.ts';
	import { parsePrompts } from '#lib/console/ai.ts';
	import {
		aiCatalogText,
		asrCatalogText,
		codeCatalogText,
		imgCatalogText
	} from '#lib/templates.ts';
	import { clock, LANGUAGE_TEXT, MAX_TERMS, uploadRecording } from '#lib/console/speech.ts';
	import { decodeFile, SAMPLE_RATE } from '#lib/speech.ts';
	import type { AsrCatalog } from '#lib/protocol/AsrCatalog.ts';
	import type { ImgCatalog } from '#lib/protocol/ImgCatalog.ts';
	import type { AiCatalog } from '#lib/protocol/AiCatalog.ts';
	import { flags } from '#lib/flags.svelte.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);

	let live = $state<LiveDashboard | null>(null);
	$effect(() => {
		const l = new LiveDashboard(undefined, `/ws/networks/${id}/live`);
		l.start();
		live = l;
		return () => l.stop();
	});
	const jobs = $derived(live ? sortedJobs(live.state) : []);

	// What to compute, in plain terms; the technical fields stay one click away.
	let template = $state<
		'pt' | 'nn' | 'pi' | 'program' | 'tt' | 'sw' | 'pytest' | 'code' | 'ai' | 'img' | 'asr'
	>('pt');
	let quality = $state<'fast' | 'normal' | 'high'>('normal');
	const QUALITY = {
		fast: { width: 960, height: 540, spp: 64, passes: 4 },
		normal: { width: 1280, height: 720, spp: 128, passes: 8 },
		high: { width: 1920, height: 1080, spp: 128, passes: 16 }
	};
	let advanced = $state(false);
	let width = $state(1280);
	let height = $state(720);
	let tile = $state(64);
	let spp = $state(128);
	let passes = $state(8);
	let units = $state(64);
	let samples = $state(16_777_216);
	let seed = $state(42);
	$effect(() => {
		({ width, height, spp, passes } = QUALITY[quality]);
	});

	// A neural network sweep (spec 0011): which settings train best. Each preset is
	// a grid of settings; every device trains one combination. Real handwriting learns
	// from more, smaller steps; every setting stays within a unit's work limit
	// (kernels::nn::MAX_WORK).
	const SWEEPS = {
		mnist: {
			quick: {
				hidden: [64, 128, 192],
				layers: [1],
				lr: [0.2, 0.4],
				batch: [16],
				steps: 2000,
				seeds: 1
			},
			normal: {
				hidden: [64, 128, 192],
				layers: [1, 2],
				lr: [0.1, 0.2, 0.4],
				batch: [16],
				steps: 3000,
				seeds: 2
			},
			deep: {
				hidden: [32, 64, 96, 128, 192, 256],
				layers: [1, 2],
				lr: [0.05, 0.1, 0.2, 0.3, 0.45],
				batch: [8, 16],
				steps: 2500,
				seeds: 2
			}
		},
		glyphs: {
			quick: {
				hidden: [32, 64, 128],
				layers: [1],
				lr: [0.05, 0.2],
				batch: [32],
				steps: 300,
				seeds: 1
			},
			normal: {
				hidden: [32, 64, 128],
				layers: [1, 2],
				lr: [0.05, 0.1, 0.2, 0.4],
				batch: [32],
				steps: 600,
				seeds: 2
			},
			deep: {
				hidden: [16, 32, 64, 128, 256],
				layers: [1, 2],
				lr: [0.02, 0.05, 0.1, 0.2, 0.4],
				batch: [16, 32],
				steps: 600,
				seeds: 2
			}
		}
	};
	let dataset = $state<keyof typeof SWEEPS>('mnist');
	let sweep = $state<keyof typeof SWEEPS.mnist>('normal');
	let nnHidden = $state('');
	let nnLayers = $state('');
	let nnLr = $state('');
	let nnBatch = $state('');
	let nnSteps = $state(600);
	let nnSeeds = $state(2);
	$effect(() => {
		const s = SWEEPS[dataset][sweep];
		nnHidden = s.hidden.join(', ');
		nnLayers = s.layers.join(', ');
		nnLr = s.lr.join(', ');
		nnBatch = s.batch.join(', ');
		nnSteps = s.steps;
		nnSeeds = s.seeds;
	});
	/** "32, 64 128" → [32, 64, 128]; values are separated by commas or spaces. */
	const list = (text: string) =>
		text
			.split(/[\s,;]+/)
			.filter((v) => v !== '')
			.map(Number)
			.filter((v) => Number.isFinite(v));
	const configs = $derived(
		list(nnHidden).length * list(nnLayers).length * list(nnLr).length * list(nnBatch).length
	);

	// The network's own program (spec 0012).
	let programs = $state<ProgramSummary[]>([]);
	$effect(() => {
		api<ProgramSummary[]>(`/api/networks/${id}/programs`).then(
			(p) => {
				programs = p;
				// The choice shown is the one used: the newest program until another is picked.
				if (!p.some((x) => x.id === untrack(() => programId))) programId = p[0]?.id ?? '';
			},
			() => (programs = [])
		);
	});
	let programId = $state('');
	const program = $derived(programs.find((p) => p.id === programId) ?? programs[0]);
	let inputMode = $state<'count' | 'file'>('count');
	let count = $state(100);
	let args = $state('');
	let argsHex = $state(false);
	let inputsFile = $state<File | null>(null);
	let quorum = $state(2);
	/** The verification chosen for an image, π or sweep job; empty is the server's own rule. */
	let check = $state('');
	/** What those jobs carry: only a choice the owner made, never the public network's. */
	const checked = $derived(network.view?.public || !check ? {} : { quorum: Number(check) });
	let onPublic = $state(false);
	const canGoPublic = $derived(
		program?.review === 'approved' && !network.view?.public && flags.on('public_programs')
	);
	void flags.load();

	/** The body of a program job, from the form. */
	async function programJob() {
		if (!program) throw new Error('Първо качете програма в раздел „Програми“.');
		const params =
			inputMode === 'count'
				? { program: program.id, count, args: encodeArgs(args, argsHex) }
				: { program: program.id, inputs: parseInputs((await inputsFile?.text()) ?? '') };
		const publicJob = canGoPublic && onPublic;
		return {
			template: 'program',
			params,
			...(publicJob ? { public: true } : network.view?.public ? {} : { quorum })
		};
	}

	// A school timetable (spec 0013): many searches, the best one wins.
	let ttSource = $state<'example' | 'file'>('example');
	let ttClasses = $state(20);
	let ttFile = $state<File | null>(null);
	let ttEffort = $state<'quick' | 'normal' | 'deep'>('normal');
	let ttSearches = $state(32);
	const TT_ITERATIONS = { quick: 500_000, normal: 2_000_000, deep: 8_000_000 };

	/** The body of a timetable job, from the form. */
	async function timetableJob() {
		const school: TtSchool =
			ttSource === 'example'
				? await api<TtSchool>(`/api/timetables/example?classes=${ttClasses}&seed=${seed}`)
				: (JSON.parse((await ttFile?.text()) ?? 'null') as TtSchool);
		if (!school) throw new Error('Изберете файл с данните на училището.');
		return {
			template: 'tt',
			params: { school, searches: ttSearches, iterations: TT_ITERATIONS[ttEffort], seed },
			...(network.view?.public ? {} : { quorum })
		};
	}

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
	async function alignmentJob() {
		const queries = parseQueries(
			swSource === 'text' ? swText : ((await swQueryFile?.text()) ?? '')
		);
		if (queries.length === 0) throw new Error('Въведете поне една последователност за търсене.');
		if (!swDatabase) throw new Error('Изберете файл с базата (FASTA).');
		if (swDatabase.size > 16 * 1024 * 1024) throw new Error('Базата е по-голяма от 16 MB.');
		return {
			template: 'sw',
			params: { alphabet: swAlphabet, queries, database: await swDatabase.text(), top: swTop },
			...(network.view?.public ? {} : { quorum })
		};
	}

	// Python tests (spec 0025): each task's solution against its tests, in the sandbox of
	// two installed agents.
	let pySource = $state<'text' | 'file'>('text');
	let pyText = $state('');
	let pyFile = $state<File | null>(null);

	/** The body of a Python test job, from the form. */
	async function pytestJob() {
		const tasks = parseTasks(pySource === 'text' ? pyText : ((await pyFile?.text()) ?? ''));
		if (tasks.length === 0) throw new Error('Добавете поне една задача.');
		return {
			template: 'pytest',
			params: { tasks },
			...(network.view?.public ? {} : { quorum })
		};
	}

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
	async function codeJob() {
		const tasks = parseCodeTasks(
			codeSource === 'text' ? codeText : ((await codeFile?.text()) ?? '')
		);
		if (tasks.length === 0) throw new Error('Добавете поне една задача.');
		return {
			template: 'code',
			params: { model: codeModel, tasks, rounds: codeRounds },
			...(network.view?.public ? {} : { quorum })
		};
	}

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
	async function aiJob() {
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
	function imgJob() {
		if (!imgChosen) throw new Error('Няма модел за картини в каталога.');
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

	async function asrJob() {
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

	let error = $state<string | null>(null);
	let busy = $state(false);

	async function start(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		error = null;
		try {
			await api<JobSummary>(`/api/networks/${id}/jobs`, {
				body:
					template === 'program'
						? await programJob()
						: template === 'ai'
							? await aiJob()
							: template === 'img'
								? imgJob()
								: template === 'asr'
									? await asrJob()
									: template === 'tt'
										? await timetableJob()
										: template === 'sw'
											? await alignmentJob()
											: template === 'pytest'
												? await pytestJob()
												: template === 'code'
													? await codeJob()
													: template === 'pi'
														? {
																template,
																params: { units, samples_per_unit: samples, seed },
																...checked
															}
														: template === 'nn'
															? {
																	template,
																	params: {
																		dataset,
																		steps: nnSteps,
																		hidden: list(nnHidden),
																		layers: list(nnLayers),
																		learning_rate: list(nnLr),
																		batch: list(nnBatch),
																		seeds: nnSeeds,
																		seed
																	},
																	...checked
																}
															: {
																	template,
																	params: { width, height, tile, spp, passes, seed },
																	...checked
																}
			});
		} catch (e) {
			error = failureText(e);
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Задачи · {network.name} · Рояк</title>
</svelte:head>

{#if admin && !consoleView.full}
	<div class="simple">
		<a class="button" href={resolve('/app/n/[id]', { id })}>Нова задача</a>
		<button
			type="button"
			class="ghost"
			onclick={() => consoleView.set(true)}
			data-testid="all-kinds"
		>
			Всички видове задачи
		</button>
	</div>
{:else if admin}
	<section class="card new">
		<h2>Нова задача</h2>
		<form onsubmit={start}>
			<div class="segmented kinds stack-sm" role="group" aria-label="Какво да се изчисли">
				<button type="button" aria-pressed={template === 'pt'} onclick={() => (template = 'pt')}>
					<Icon name="image" size={16} /> Изображение
				</button>
				<button
					type="button"
					aria-pressed={template === 'nn'}
					onclick={() => (template = 'nn')}
					data-testid="kind-nn"
				>
					<Icon name="network" size={16} /> Невронна мрежа
				</button>
				<button type="button" aria-pressed={template === 'pi'} onclick={() => (template = 'pi')}>
					<Icon name="atom" size={16} /> Числото π
				</button>
				<button
					type="button"
					aria-pressed={template === 'tt'}
					onclick={() => (template = 'tt')}
					data-testid="kind-tt"
				>
					<Icon name="school" size={16} /> Разписание
				</button>
				<button
					type="button"
					aria-pressed={template === 'sw'}
					onclick={() => (template = 'sw')}
					data-testid="kind-sw"
				>
					<Icon name="dna" size={16} /> Последователности
				</button>
				<button
					type="button"
					aria-pressed={template === 'pytest'}
					onclick={() => (template = 'pytest')}
					data-testid="kind-pytest"
				>
					<Icon name="check" size={16} /> Тестове на Python
				</button>
				{#if flags.on('ai_jobs')}
					<button
						type="button"
						aria-pressed={template === 'code'}
						onclick={() => (template = 'code')}
						data-testid="kind-code"
					>
						<Icon name="code" size={16} /> Код с ИИ
					</button>
					<button
						type="button"
						aria-pressed={template === 'ai'}
						onclick={() => (template = 'ai')}
						data-testid="kind-ai"
					>
						<Icon name="chip" size={16} /> Текст с ИИ
					</button>
					<button
						type="button"
						aria-pressed={template === 'img'}
						onclick={() => (template = 'img')}
						data-testid="kind-img"
					>
						<Icon name="image" size={16} /> Картини с ИИ
					</button>
					{#if !network.view?.public}
						<button
							type="button"
							aria-pressed={template === 'asr'}
							onclick={() => (template = 'asr')}
							data-testid="kind-asr"
						>
							<Icon name="mic" size={16} /> Реч в текст
						</button>
					{/if}
				{/if}
				<button
					type="button"
					aria-pressed={template === 'program'}
					onclick={() => (template = 'program')}
					data-testid="kind-program"
				>
					<Icon name="code" size={16} /> Своя програма
				</button>
			</div>

			{#if template === 'pt'}
				<p class="muted">
					Реалистично изображение чрез проследяване на лъчи. По-високото качество отнема повече
					време.
				</p>
				<div class="segmented" role="group" aria-label="Качество">
					<button
						type="button"
						aria-pressed={quality === 'fast'}
						onclick={() => (quality = 'fast')}
					>
						Бързо
					</button>
					<button
						type="button"
						aria-pressed={quality === 'normal'}
						onclick={() => (quality = 'normal')}
					>
						Нормално
					</button>
					<button
						type="button"
						aria-pressed={quality === 'high'}
						onclick={() => (quality = 'high')}
					>
						Високо
					</button>
				</div>
			{:else if template === 'nn'}
				<p class="muted">
					Търси с кои настройки малка невронна мрежа се учи най-добре да разпознава ръкописни цифри.
					Всяко устройство обучава една настройка, а резултатите се подреждат в класация.
				</p>
				<div class="segmented stack-sm" role="group" aria-label="Цифри за обучение">
					<button
						type="button"
						aria-pressed={dataset === 'mnist'}
						onclick={() => (dataset = 'mnist')}
						data-testid="dataset-mnist"
					>
						Истински почерк (MNIST)
					</button>
					<button
						type="button"
						aria-pressed={dataset === 'glyphs'}
						onclick={() => (dataset = 'glyphs')}
						data-testid="dataset-glyphs"
					>
						Рисувани от компютъра
					</button>
				</div>
				<p class="muted small">
					{dataset === 'mnist'
						? 'Цифри, написани на ръка от 500 души: 10 000 за учене и 2 000 за проверка (2,4 MB, изтегля се веднъж на устройство).'
						: 'Цифри, които всяко устройство рисува само: нищо не се изтегля.'}
				</p>
				<div class="segmented stack-sm" role="group" aria-label="Обхват на търсенето">
					<button type="button" aria-pressed={sweep === 'quick'} onclick={() => (sweep = 'quick')}>
						Бързо сравнение
					</button>
					<button
						type="button"
						aria-pressed={sweep === 'normal'}
						onclick={() => (sweep = 'normal')}
					>
						Нормално
					</button>
					<button type="button" aria-pressed={sweep === 'deep'} onclick={() => (sweep = 'deep')}>
						Задълбочено
					</button>
				</div>
				<p class="muted small" data-testid="sweep-size">
					{configs} настройки × {nnSeeds}
					{nnSeeds === 1 ? 'обучение' : 'обучения'} = {configs * nnSeeds} части
				</p>
			{:else if template === 'tt'}
				<p class="muted">
					Седмичното разписание на училище: без застъпвания и прозорци за учениците, с възможно
					най-малко прозорци за учителите. Всяко устройство търси от различно начало; печели
					най-доброто, а сървърът проверява оценката на всяко.
				</p>
				<div class="segmented stack-sm" role="group" aria-label="Данни">
					<button
						type="button"
						aria-pressed={ttSource === 'example'}
						onclick={() => (ttSource = 'example')}
					>
						Примерно училище
					</button>
					<button
						type="button"
						aria-pressed={ttSource === 'file'}
						onclick={() => (ttSource = 'file')}
						data-testid="tt-file-mode"
					>
						Данни от файл
					</button>
				</div>
				{#if ttSource === 'example'}
					<label>
						Паралелки
						<select bind:value={ttClasses} data-testid="tt-classes">
							{#each [5, 10, 20, 30, 40, 60] as n (n)}
								<option value={n}>{n} (гимназия, 8.–12. клас)</option>
							{/each}
						</select>
					</label>
				{:else}
					<label>
						Файл с училището (JSON)
						<FilePick
							accept=".json,application/json"
							required
							data-testid="tt-file"
							onchange={(e) => (ttFile = e.currentTarget.files?.[0] ?? null)}
						/>
					</label>
				{/if}
				<p class="muted">
					Своето училище въведете или внесете от таблица в раздел
					<a href={resolve('/app/n/[id]/schools', { id })}>„Училища“</a> и търсете разписание оттам.
				</p>
				<div class="segmented stack-sm" role="group" aria-label="Колко да се търси">
					<button
						type="button"
						aria-pressed={ttEffort === 'quick'}
						onclick={() => (ttEffort = 'quick')}
						data-testid="tt-quick"
					>
						Бързо
					</button>
					<button
						type="button"
						aria-pressed={ttEffort === 'normal'}
						onclick={() => (ttEffort = 'normal')}
					>
						Нормално
					</button>
					<button
						type="button"
						aria-pressed={ttEffort === 'deep'}
						onclick={() => (ttEffort = 'deep')}
					>
						Задълбочено
					</button>
				</div>
				<div class="fields">
					<label>
						Търсения <input
							type="number"
							min="1"
							max="500"
							bind:value={ttSearches}
							data-testid="tt-searches"
						/>
					</label>
					{#if !network.view?.public}
						<label>
							Проверка
							<select bind:value={quorum} data-testid="tt-quorum">
								<option value={1}>1 резултат (вярвам на устройствата)</option>
								<option value={2}>2 съвпадащи резултата</option>
								<option value={3}>3 съвпадащи резултата</option>
							</select>
						</label>
					{/if}
				</div>
			{:else if template === 'sw'}
				<p class="muted">
					Търси в база от известни гени или белтъци тези, които най-много приличат на вашите, и
					показва как се подреждат една спрямо друга (точният алгоритъм на Смит и Уотърман). Всяко
					устройство сравнява част от базата; две устройства проверяват всяка част, а сървърът
					пресмята наново най-доброто съвпадение.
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
					<button
						type="button"
						aria-pressed={swSource === 'text'}
						onclick={() => (swSource = 'text')}
					>
						Въвеждане
					</button>
					<button
						type="button"
						aria-pressed={swSource === 'file'}
						onclick={() => (swSource = 'file')}
					>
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
			{:else if template === 'pytest'}
				<p class="muted">
					Проверява решения на Python срещу техните тестове. Всяка задача се пуска в затворена среда
					(Python в WebAssembly, без мрежа и без достъп до файловете на компютъра) на две
					инсталирани програми Рояк, които трябва да получат един и същ резултат. Браузърите и
					сървърът не изпълняват този код.
				</p>
				<div class="segmented stack-sm" role="group" aria-label="Откъде са задачите">
					<button
						type="button"
						aria-pressed={pySource === 'text'}
						onclick={() => (pySource = 'text')}
					>
						Въвеждане
					</button>
					<button
						type="button"
						aria-pressed={pySource === 'file'}
						onclick={() => (pySource = 'file')}
					>
						От файл
					</button>
				</div>
				{#if pySource === 'text'}
					<label>
						Задачи (JSON Lines: по една на ред, с полета „id“, „solution“ и „tests“; тестовете са
						функции test_… с assert)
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
			{:else if template === 'code'}
				<p class="muted">
					Езиков модел пише решение на всяка задача на Python. Пише го инсталирана програма Рояк,
					която има модела: тя пуска видимите тестове и поправя кода, докато минат. После две други
					програми проверяват решението и със скритите тестове, които пишещата не вижда. Решена е
					задачата, чиито тестове минават при проверката.
				</p>
				<div class="fields">
					<label>
						Модел
						<select bind:value={codeModel} data-testid="code-model">
							{#each codeModels as m (m.id)}
								<option value={m.id}>{m.name} · {gb(m)} GB · {m.license}</option>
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
					<button
						type="button"
						aria-pressed={codeSource === 'text'}
						onclick={() => (codeSource = 'text')}
					>
						Въвеждане
					</button>
					<button
						type="button"
						aria-pressed={codeSource === 'file'}
						onclick={() => (codeSource = 'file')}
					>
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
			{:else if template === 'ai'}
				<p class="muted">
					Езиков модел отговаря на много въпроси наведнъж. Всеки компютър с видеокарта пуска целия
					модел в браузъра и отговаря на част от тях: нищо не излиза извън устройствата и сървъра.
					Телефоните и таблетите не участват в тези задачи: моделите са стотици MB, затова те
					изчисляват другите видове задачи.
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
					{aiChosen?.licence}. Малките модели си измислят факти: добри са за преразказ, редакция и
					превод, не за справки.
				</p>
				<label>
					Указания към модела
					<input bind:value={aiSystem} maxlength="2000" data-testid="ai-system" />
				</label>
				<div class="segmented stack-sm" role="group" aria-label="Въпроси">
					<button
						type="button"
						aria-pressed={aiSource === 'text'}
						onclick={() => (aiSource = 'text')}
					>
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
			{:else if template === 'img'}
				<p class="muted">
					Модел рисува по една картина за всяко описание. Всеки компютър с модела рисува цели
					картини, по една наведнъж, и много компютри рисуват едновременно. Две картини на едно
					описание от различни видеокарти се различават в последните битове, затова се сравняват по
					близост.
				</p>
				{#if imgModels.length === 0}
					<p class="notice">
						В каталога още няма модел за картини: модел влиза в него, след като допустимата разлика
						между видеокартите е измерена.
					</p>
				{:else}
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
				{/if}
			{:else if template === 'asr'}
				<p class="muted">
					Записът на урок или разговор става текст. Браузърът го реже в паузите на части до 28
					секунди и всеки компютър с видеокарта превръща в текст някои от тях. Записът стига само до
					компютрите на тази мрежа и се изтрива от сървъра, щом текстът е готов.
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
					Устройствата изтеглят модела веднъж и го пазят. Лиценз: {asrChosen?.licence}. На български
					моделът греши около една на девет думи: прегледайте текста, преди да го използвате.
				</p>
				{#if asrStep}<p class="notice" role="status">{asrStep}</p>{/if}
			{:else if template === 'program'}
				{#if programs.length === 0}
					<p class="muted">
						Първо качете програма в раздел <a href={resolve('/app/n/[id]/programs', { id })}>
							„Програми“
						</a>.
					</p>
				{:else}
					<p class="muted">
						Вашата програма изчислява всяка част на отделно устройство; резултатите се теглят като
						файл.
					</p>
					<div class="fields">
						<label>
							Програма
							<select bind:value={programId} data-testid="job-program">
								{#each programs as p (p.id)}
									<option value={p.id}>{p.name}</option>
								{/each}
							</select>
						</label>
						{#if !(canGoPublic && onPublic) && !network.view?.public}
							<label>
								Проверка
								<select bind:value={quorum} data-testid="job-quorum">
									<option value={1}>1 резултат (вярвам на устройствата)</option>
									<option value={2}>2 съвпадащи резултата</option>
									<option value={3}>3 съвпадащи резултата</option>
								</select>
							</label>
						{/if}
					</div>
					<div class="segmented stack-sm" role="group" aria-label="Входове">
						<button
							type="button"
							aria-pressed={inputMode === 'count'}
							onclick={() => (inputMode = 'count')}
						>
							Брой части
						</button>
						<button
							type="button"
							aria-pressed={inputMode === 'file'}
							onclick={() => (inputMode = 'file')}
							data-testid="inputs-file-mode"
						>
							Входове от файл
						</button>
					</div>
					{#if inputMode === 'count'}
						<p class="muted small">
							Част <em>i</em> получава числото <em>i</em> (4 байта) и общите аргументи.
						</p>
						<div class="fields">
							<label>
								Части <input
									type="number"
									min="1"
									max="20000"
									bind:value={count}
									data-testid="job-count"
								/>
							</label>
							<label>
								Общи аргументи <input
									bind:value={args}
									placeholder={argsHex ? '40420f0000000000' : 'текст'}
								/>
							</label>
							<label class="check">
								<input type="checkbox" bind:checked={argsHex} /> шестнадесетично
							</label>
						</div>
					{:else}
						<p class="muted small">
							По един вход на ред (текст) или JSON масив от низове в base64.
						</p>
						<label>
							Файл с входове
							<FilePick
								required
								data-testid="job-inputs"
								onchange={(e) => (inputsFile = e.currentTarget.files?.[0] ?? null)}
							/>
						</label>
					{/if}
					{#if canGoPublic}
						<label class="check">
							<input type="checkbox" bind:checked={onPublic} data-testid="job-public" />
							На общата мрежа: програмата е одобрена и може да се изчислява от всички доброволци
						</label>
					{/if}
				{/if}
			{:else}
				<p class="muted">Числото π по метода Монте Карло: точен, проверим резултат.</p>
			{/if}

			<details
				bind:open={advanced}
				hidden={template === 'program' ||
					template === 'tt' ||
					template === 'ai' ||
					template === 'img' ||
					template === 'asr'}
			>
				<summary>Подробни настройки</summary>
				<div class="fields">
					{#if template === 'nn'}
						<label>Неврони в слой <input bind:value={nnHidden} inputmode="numeric" /></label>
						<label>Скрити слоеве <input bind:value={nnLayers} inputmode="numeric" /></label>
						<label>Скорост на учене <input bind:value={nnLr} inputmode="decimal" /></label>
						<label>Партида <input bind:value={nnBatch} inputmode="numeric" /></label>
						<label>Стъпки <input type="number" min="1" max="5000" bind:value={nnSteps} /></label>
						<label>
							Обучения на настройка <input type="number" min="1" max="5" bind:value={nnSeeds} />
						</label>
					{:else if template === 'pi'}
						<label>Части <input type="number" min="1" max="10000" bind:value={units} /></label>
						<label>
							Проби на част <input type="number" min="1" max="1073741824" bind:value={samples} />
						</label>
					{:else}
						<label>Ширина <input type="number" min="16" max="2048" bind:value={width} /></label>
						<label>Височина <input type="number" min="16" max="2048" bind:value={height} /></label>
						<label>Плочка <input type="number" min="8" max="128" bind:value={tile} /></label>
						<label>
							Проби на проход <input type="number" min="1" max="1024" bind:value={spp} />
						</label>
						<label>Проходи <input type="number" min="1" max="256" bind:value={passes} /></label>
					{/if}
					<label>Начално число <input type="number" min="0" bind:value={seed} /></label>
					{#if !network.view?.public}
						<label>
							Проверка
							<select bind:value={check} data-testid="job-check">
								<option value="">Както е по правилата на сървъра</option>
								<option value="1">1 резултат: върви и с едно устройство</option>
								<option value="2">2 съвпадащи резултата: нужни са две устройства</option>
							</select>
						</label>
					{/if}
				</div>
			</details>
			{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
			<button type="submit" class="lg" disabled={busy} data-testid="start-job">Пусни</button>
		</form>
	</section>
{/if}

<JobList {jobs} />

<style>
	.simple {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-3);
		margin-bottom: var(--s-4);
	}
	h2 {
		font-size: var(--text-lg);
		margin: 0 0 var(--s-3);
	}
	.new form {
		display: grid;
		gap: var(--s-4);
	}
	.new p {
		margin: 0;
	}
	/* Six kinds do not fit one row with their icons: they wrap, as rounded rectangles. */
	.kinds {
		justify-self: stretch;
		grid-auto-flow: row;
		grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
		border-radius: 14px;
	}
	.kinds button {
		border-radius: 11px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
	}
	.kinds :global(svg) {
		flex-shrink: 0;
	}
	details summary {
		cursor: pointer;
		font-weight: 600;
		font-size: var(--text-sm);
	}
	.check {
		display: flex;
		gap: var(--s-2);
		align-items: center;
	}
	.check input {
		width: auto;
	}
	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
		gap: var(--s-3);
		margin-top: var(--s-3);
	}
	.new button[type='submit'] {
		justify-self: start;
	}
	.small {
		font-size: var(--text-xs);
	}
	/* Phones: three long choices read better as a column than squeezed in a row. */
	@media (max-width: 480px) {
		.stack-sm {
			grid-auto-flow: row;
		}
	}

	/* Phones: what to compute is a rail of chips to swipe, not six stacked rows. */
	@media (max-width: 760px) {
		.kinds {
			display: flex;
			gap: 6px;
			margin: 0 calc(-1 * var(--s-5));
			padding: 0 var(--s-5);
			overflow-x: auto;
			scroll-snap-type: x proximity;
			scroll-padding-inline: var(--s-5);
			scrollbar-width: none;
			background: none;
			border-radius: 0;
		}
		.kinds::-webkit-scrollbar {
			display: none;
		}
		.kinds button {
			flex: none;
			scroll-snap-align: start;
			min-height: 44px;
			padding: 8px 16px;
			border-radius: var(--pill);
			white-space: nowrap;
			background: rgb(118 118 128 / 0.12);
		}
		.kinds button :global(svg) {
			display: inline;
		}
	}
</style>
