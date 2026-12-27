<script lang="ts">
	import { OTHER, switchLanguage } from './language.ts';
</script>

<button
	class="switch"
	lang={OTHER.lang}
	onclick={switchLanguage}
	aria-label="{OTHER.short}: {OTHER.name}"
	title={OTHER.name}
	data-testid="language-switch"
>
	{OTHER.short}
</button>

<style>
	.switch {
		width: 40px;
		height: 40px;
		min-height: 40px;
		padding: 0;
		border-radius: 50%;
		background: transparent;
		color: var(--text);
		box-shadow: none;
		flex: none;
		font-family: var(--font-mono);
		font-size: 0.8125rem;
		font-weight: 600;
	}
	.switch::after {
		display: none;
	}
	@media (hover: hover) {
		.switch:hover {
			background: var(--fill-strong);
			box-shadow: none;
		}
	}
	@media (max-width: 760px) {
		.switch {
			width: 38px;
			height: 38px;
			min-height: 38px;
		}
	}
</style>
