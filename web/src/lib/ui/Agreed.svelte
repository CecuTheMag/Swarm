<script lang="ts">
	import { resolve } from '$app/paths';

	// The question before a recording is sent (spec 0055): the voices in it are people's.
	let { checked = $bindable(false) }: { checked?: boolean } = $props();
</script>

<div class="agreed">
	<label>
		<input type="checkbox" bind:checked data-testid="agreed" />
		<span>Хората, които се чуват, са съгласни да бъдат записани. За ученици: и родителите им.</span>
	</label>
	<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a #section is added -->
	<a href={resolve('/privacy') + '#recordings'}>Какво става със записа и образец за съгласие</a>
</div>

<style>
	.agreed {
		display: grid;
		gap: var(--s-1);
		justify-items: start;
	}
	label {
		display: flex;
		gap: var(--s-3);
		align-items: start;
		font-weight: 400;
	}
	input {
		flex: none;
		width: auto;
		margin-top: 4px;
	}
	a {
		font-size: var(--text-sm);
	}
</style>
