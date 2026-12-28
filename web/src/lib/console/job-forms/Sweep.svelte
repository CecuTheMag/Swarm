<script lang="ts">
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import Advanced from './Advanced.svelte';
	import { chosenCheck } from './check.ts';

	const network = useNetwork();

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
	let seed = $state(42);
	/** The verification chosen; empty is the server's own rule. */
	let check = $state('');

	/** The body of the job, from the form. */
	export function job() {
		return {
			template: 'nn',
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
			...chosenCheck(network.view, check)
		};
	}
</script>

<p class="muted">
	Търси с кои настройки малка невронна мрежа се учи най-добре да разпознава ръкописни цифри. Всяко
	устройство обучава една настройка, а резултатите се подреждат в класация.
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
	<button type="button" aria-pressed={sweep === 'normal'} onclick={() => (sweep = 'normal')}>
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

<Advanced bind:seed bind:check>
	<label>Неврони в слой <input bind:value={nnHidden} inputmode="numeric" /></label>
	<label>Скрити слоеве <input bind:value={nnLayers} inputmode="numeric" /></label>
	<label>Скорост на учене <input bind:value={nnLr} inputmode="decimal" /></label>
	<label>Партида <input bind:value={nnBatch} inputmode="numeric" /></label>
	<label>Стъпки <input type="number" min="1" max="5000" bind:value={nnSteps} /></label>
	<label>
		Обучения на настройка <input type="number" min="1" max="5" bind:value={nnSeeds} />
	</label>
</Advanced>
