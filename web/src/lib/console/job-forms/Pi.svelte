<script lang="ts">
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import Advanced from './Advanced.svelte';
	import { chosenCheck } from './check.ts';

	const network = useNetwork();

	let units = $state(64);
	let samples = $state(16_777_216);
	let seed = $state(42);
	/** The verification chosen; empty is the server's own rule. */
	let check = $state('');

	/** The body of the job, from the form. */
	export function job() {
		return {
			template: 'pi',
			params: { units, samples_per_unit: samples, seed },
			...chosenCheck(network.view, check)
		};
	}
</script>

<p class="muted">Числото π по метода Монте Карло: точен, проверим резултат.</p>

<Advanced bind:seed bind:check>
	<label>Части <input type="number" min="1" max="10000" bind:value={units} /></label>
	<label>
		Проби на част <input type="number" min="1" max="1073741824" bind:value={samples} />
	</label>
</Advanced>
