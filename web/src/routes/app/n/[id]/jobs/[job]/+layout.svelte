<script lang="ts">
	// What every kind of job has under its result (spec 0066).
	import { page } from '$app/state';
	import Took from '#lib/console/Took.svelte';

	let { children } = $props();
</script>

{@render children()}
<Took of="/api/networks/{page.params.id}/jobs/{page.params.job}" />
