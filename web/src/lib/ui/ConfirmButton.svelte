<script lang="ts">
	// A destructive action in two taps: the first asks, the second does it. Nothing is
	// lost to a stray click, and there is no dialog to dismiss.
	let {
		label,
		confirm,
		onconfirm,
		testid,
		size = 'sm'
	}: {
		label: string;
		confirm: string;
		onconfirm: () => void | Promise<void>;
		testid?: string;
		size?: 'sm' | 'md';
	} = $props();
	let asking = $state(false);
	let button = $state<HTMLButtonElement>();

	async function click(event: MouseEvent) {
		if (!asking) {
			asking = true;
			return;
		}
		// The second half of a double click is a habit, not an answer.
		if (event.detail > 1) return;
		asking = false;
		await onconfirm();
	}

	// The question waits as long as the person needs; it goes when they turn to something
	// else. Safari does not focus a button that is clicked, so losing focus is not enough.
	function elsewhere(event: PointerEvent) {
		if (!button?.contains(event.target as Node)) asking = false;
	}
</script>

<svelte:window
	onpointerdown={elsewhere}
	onkeydown={(event) => {
		if (event.key === 'Escape') asking = false;
	}}
/>

<button
	bind:this={button}
	type="button"
	class={asking ? 'danger' : 'secondary'}
	class:sm={size === 'sm'}
	onclick={click}
	onblur={() => (asking = false)}
	data-testid={testid}
	aria-live="polite"
>
	{asking ? confirm : label}
</button>
