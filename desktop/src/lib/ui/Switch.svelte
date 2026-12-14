<script lang="ts">
	// An on/off switch: a checkbox underneath, so the keyboard and screen readers know it.
	let {
		checked = $bindable(false),
		disabled = false,
		label,
		onchange
	}: {
		checked?: boolean;
		disabled?: boolean;
		label: string;
		onchange?: (e: Event) => void;
	} = $props();
</script>

<input type="checkbox" role="switch" class="switch" bind:checked
	{disabled}
	{onchange}
	aria-label={label}
/>

<style>
	.switch {
		appearance: none;
		-webkit-appearance: none;
		position: relative;
		flex: none;
		width: 38px;
		height: 22px;
		margin: 0;
		border-radius: 999px;
		background: color-mix(in srgb, var(--text) 16%, transparent);
		border: 1px solid var(--border-strong);
		transition:
			background-color var(--fast) var(--ease),
			border-color var(--fast) var(--ease);
	}

	.switch::before {
		content: '';
		position: absolute;
		top: 2px;
		left: 2px;
		width: 16px;
		height: 16px;
		border-radius: 50%;
		background: #fff;
		box-shadow:
			0 1px 2px rgb(0 0 0 / 0.25),
			0 2px 6px -2px rgb(0 0 0 / 0.3);
		transition: transform var(--base) var(--ease);
	}

	.switch:checked {
		background: var(--brand);
		border-color: color-mix(in srgb, var(--brand-deep) 50%, transparent);
	}

	.switch:checked::before {
		transform: translateX(16px);
	}

	.switch:focus-visible {
		outline: 2px solid var(--brand-ink);
		outline-offset: 2px;
	}

	.switch:disabled {
		opacity: 0.45;
	}
</style>
