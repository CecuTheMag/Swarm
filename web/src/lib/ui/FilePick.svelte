<script lang="ts">
	// A file field in the language of the page: the browser's own says „Choose file“ in the
	// browser's language. The field itself lies over the drawing, unseen, so clicking,
	// dropping a file on it, the keyboard and `required` work as they always do.
	import type { HTMLInputAttributes } from 'svelte/elements';

	let {
		onchange,
		...rest
	}: Omit<HTMLInputAttributes, 'type' | 'class' | 'style' | 'files' | 'value'> = $props();

	let picked = $state<string[]>([]);
</script>

<span class="pick" class:disabled={rest.disabled}>
	<input
		{...rest}
		type="file"
		onchange={(e) => {
			picked = [...(e.currentTarget.files ?? [])].map((f) => f.name);
			onchange?.(e);
		}}
	/>
	<span class="choose" aria-hidden="true">
		{rest.multiple ? 'Избери файлове' : 'Избери файл'}
	</span>
	<span class="name" class:muted={picked.length === 0} aria-hidden="true">
		{#if picked.length === 0}Няма избран файл{:else if picked.length === 1}{picked[0]}{:else}{picked.length}
			файла{/if}
	</span>
</span>

<style>
	.pick {
		position: relative;
		display: flex;
		align-items: center;
		gap: 12px;
		min-width: 0;
		min-height: 50px;
		padding: 7px 8px;
		border: 1px solid var(--border-strong);
		border-radius: var(--radius);
		background: var(--bg-elevated);
		font-weight: 400;
	}
	.pick:focus-within {
		outline: 2px solid var(--brand-ink);
		outline-offset: 2px;
	}
	.pick.disabled {
		opacity: 0.55;
	}
	input {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		margin: 0;
		padding: 0;
		opacity: 0;
		cursor: pointer;
	}
	input:disabled {
		cursor: default;
	}
	.choose {
		flex: none;
		padding: 7px 14px;
		border: 1px solid var(--border-strong);
		border-radius: var(--pill);
		background: var(--fill);
		font-size: var(--text-xs);
		font-weight: 560;
	}
	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-sm);
	}
	@media (hover: hover) {
		.pick:not(.disabled):hover {
			border-color: color-mix(in srgb, var(--brand) 40%, var(--border-strong));
		}
	}
</style>
