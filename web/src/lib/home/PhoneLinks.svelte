<script lang="ts">
	import { resolve } from '$app/paths';
	import Icon from '#lib/ui/Icon.svelte';
</script>

<!-- Phones: what the footer holds elsewhere -->
<nav class="more" aria-label="Още">
	<h2>Още</h2>
	<ul class="rows">
		<li>
			<a href={resolve('/join')}>
				<Icon name="key" size={20} /><span>Включи се с код</span><Icon name="chevron" size={18} />
			</a>
		</li>
		<li>
			<a href={resolve('/selftest')}>
				<Icon name="check" size={20} /><span>Самопроверка</span><Icon name="chevron" size={18} />
			</a>
		</li>
		<li>
			<a href={resolve('/verify')}>
				<Icon name="check" size={20} /><span>Провери сам</span><Icon name="chevron" size={18} />
			</a>
		</li>
		<li>
			<a href={resolve('/app')}>
				<Icon name="grid" size={20} /><span>Моите мрежи</span><Icon name="chevron" size={18} />
			</a>
		</li>
		<li>
			<a href={resolve('/guide')}>
				<Icon name="info" size={20} /><span>Ръководство</span><Icon name="chevron" size={18} />
			</a>
		</li>
		<li>
			<a href={resolve('/download')}>
				<Icon name="chip" size={20} /><span>Приложение за компютър</span>
				<Icon name="chevron" size={18} />
			</a>
		</li>
		<li>
			<a href={resolve('/privacy')}>
				<Icon name="lock" size={20} /><span>Поверителност</span><Icon name="chevron" size={18} />
			</a>
		</li>
	</ul>
	<p class="muted fine">
		Доброволен суперкомпютър в браузъра. Отворен код, без инсталиране, без лични данни. ©
		{new Date().getFullYear()} Рояк · GPL-3.0
	</p>
</nav>

<style>
	.more {
		display: none;
	}
	@media (max-width: 760px) {
		/* The footer's links, as a native list. */
		.more {
			display: block;
			padding-top: var(--s-7);
		}
		.more h2 {
			font-family: var(--font-mono);
			font-size: 0.75rem;
			font-weight: 500;
			letter-spacing: 0.12em;
			text-transform: uppercase;
			color: var(--faint);
			margin: 0 0 var(--s-2) var(--s-4);
		}
		.rows {
			list-style: none;
			margin: 0;
			padding: 0;
			background: var(--bg-elevated);
			border: 1px solid var(--border);
			border-radius: var(--radius-lg);
			overflow: hidden;
		}
		.rows li + li {
			border-top: 1px solid var(--border);
		}
		.rows a {
			display: flex;
			align-items: center;
			gap: var(--s-3);
			min-height: 54px;
			padding: 0 var(--s-4);
			color: var(--text);
			text-decoration: none;
			-webkit-tap-highlight-color: transparent;
			transition: background-color var(--fast) var(--ease);
		}
		.rows a:active {
			background: var(--fill);
		}
		.rows a > :global(svg:first-child) {
			color: var(--brand-ink);
		}
		.rows a > :global(svg:last-child) {
			color: var(--faint);
		}
		.rows span {
			flex: 1;
		}
		.fine {
			margin: var(--s-4) var(--s-4) 0;
			font-size: var(--text-xs);
		}
	}
</style>
