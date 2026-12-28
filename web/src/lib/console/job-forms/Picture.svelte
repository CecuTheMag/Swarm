<script lang="ts">
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import Advanced from './Advanced.svelte';
	import { chosenCheck } from './check.ts';

	const network = useNetwork();

	let quality = $state<'fast' | 'normal' | 'high'>('normal');
	const QUALITY = {
		fast: { width: 960, height: 540, spp: 64, passes: 4 },
		normal: { width: 1280, height: 720, spp: 128, passes: 8 },
		high: { width: 1920, height: 1080, spp: 128, passes: 16 }
	};
	let width = $state(1280);
	let height = $state(720);
	let tile = $state(64);
	let spp = $state(128);
	let passes = $state(8);
	let seed = $state(42);
	/** The verification chosen; empty is the server's own rule. */
	let check = $state('');
	$effect(() => {
		({ width, height, spp, passes } = QUALITY[quality]);
	});

	/** The body of the job, from the form. */
	export function job() {
		return {
			template: 'pt',
			params: { width, height, tile, spp, passes, seed },
			...chosenCheck(network.view, check)
		};
	}
</script>

<p class="muted">
	Реалистично изображение чрез проследяване на лъчи. По-високото качество отнема повече време.
</p>
<div class="segmented" role="group" aria-label="Качество">
	<button type="button" aria-pressed={quality === 'fast'} onclick={() => (quality = 'fast')}>
		Бързо
	</button>
	<button type="button" aria-pressed={quality === 'normal'} onclick={() => (quality = 'normal')}>
		Нормално
	</button>
	<button type="button" aria-pressed={quality === 'high'} onclick={() => (quality = 'high')}>
		Високо
	</button>
</div>

<Advanced bind:seed bind:check>
	<label>Ширина <input type="number" min="16" max="2048" bind:value={width} /></label>
	<label>Височина <input type="number" min="16" max="2048" bind:value={height} /></label>
	<label>Плочка <input type="number" min="8" max="128" bind:value={tile} /></label>
	<label>
		Проби на проход <input type="number" min="1" max="1024" bind:value={spp} />
	</label>
	<label>Проходи <input type="number" min="1" max="256" bind:value={passes} /></label>
</Advanced>
