<script lang="ts">
	import type { Snippet } from 'svelte';
	import { useNetwork } from '#lib/console/networks.svelte.ts';

	// The technical fields of a job, one click away.
	let {
		seed = $bindable(),
		check = $bindable(),
		children
	}: { seed: number; check: string; children: Snippet } = $props();
	const network = useNetwork();
</script>

<details>
	<summary>Подробни настройки</summary>
	<div class="fields">
		{@render children()}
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

<style>
	summary {
		cursor: pointer;
		font-weight: 600;
		font-size: var(--text-sm);
	}
</style>
