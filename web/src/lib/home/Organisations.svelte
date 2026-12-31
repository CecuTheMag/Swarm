<script lang="ts">
	import { resolve } from '$app/paths';
	import Icon, { type IconName } from '#lib/ui/Icon.svelte';
	import Logo from '#lib/ui/Logo.svelte';
	import { reveal } from '#lib/ui/reveal.ts';

	const features: { icon: IconName; title: string; text: string }[] = [
		{
			icon: 'chip',
			title: 'Своя мрежа',
			text: 'Кабинет, лаборатория или екип: устройствата в нея изчисляват само вашите задачи.'
		},
		{
			icon: 'phone',
			title: 'Устройства с един код',
			text: 'Връзка или QR код. Можете да изисквате одобрение за всяко ново устройство.'
		},
		{
			icon: 'pause',
			title: 'Пълен контрол',
			text: 'Пауза на едно или на всички, максимална мощност и работно време, например само след часовете.'
		},
		{
			icon: 'shield',
			title: 'Екип с роли',
			text: 'Собственици, администратори и наблюдатели, поканени с лична връзка.'
		},
		{
			icon: 'code',
			title: 'Програмен интерфейс',
			text: 'Ключове за API: вашите програми пускат задачи и четат резултатите.'
		},
		{
			icon: 'image',
			title: 'На живо',
			text: 'Всяко устройство и всяка задача в реално време и изглед за голям екран.'
		}
	];
	let feature = $state(-1);
	// The rosette: six cells round the mark, pointy-top, touching.
	const R = 44;
	const rosette = features.map((f, i) => {
		const a = (Math.PI / 3) * i - Math.PI / 2 + Math.PI / 6;
		const d = Math.sqrt(3) * R + 8;
		return { ...f, x: Math.cos(a) * d, y: Math.sin(a) * d };
	});
	const hexD = (r: number) =>
		Array.from({ length: 6 }, (_, k) => {
			const a = (Math.PI / 3) * k + Math.PI / 6;
			return `${k ? 'L' : 'M'}${(r * Math.cos(a)).toFixed(2)} ${(r * Math.sin(a)).toFixed(2)}`;
		}).join(' ') + 'Z';
</script>

<!-- ============ Organisations ============ -->
<section id="organisations" class="section">
	<div class="section-head" use:reveal>
		<span class="eyebrow">05 · За организации</span>
		<h2>Вашата собствена <span class="serif">мрежа</span> от устройства.</h2>
		<p class="muted">
			Училища, лаборатории и изследователски екипи създават своя мрежа, добавят устройства и ги
			управляват от едно място.
		</p>
	</div>
	<div class="org" use:reveal>
		<svg class="rosette" viewBox="-150 -150 300 300" aria-hidden="true">
			<g class="center">
				<path d={hexD(R)} />
				<g transform="translate(-20 -20)"><Logo size={40} /></g>
			</g>
			{#each rosette as c, i (c.title)}
				<!-- svelte-ignore a11y_no_static_element_interactions -->
				<g
					class="petal"
					class:on={feature === i}
					transform="translate({c.x.toFixed(1)} {c.y.toFixed(1)})"
					style:--i={i}
					onpointerenter={() => (feature = i)}
					onpointerleave={() => (feature = -1)}
				>
					<path d={hexD(R)} />
					<g transform="translate(-11 -11)"><Icon name={c.icon} size={22} /></g>
				</g>
			{/each}
		</svg>
		<ul class="features">
			{#each features as f, i (f.title)}
				<li
					class:on={feature === i}
					onpointerenter={() => (feature = i)}
					onpointerleave={() => (feature = -1)}
				>
					<h3><Icon name={f.icon} size={18} /> {f.title}</h3>
					<p class="muted">{f.text}</p>
				</li>
			{/each}
		</ul>
	</div>
	<div class="org-cta" use:reveal>
		<a class="button lg" href={resolve('/login')}>
			Вход <Icon name="arrow" size={18} />
		</a>
		<span class="muted">
			Нямате профил? <a href={resolve('/access')}>Поискайте достъп</a> и ще получите връзка, с която го
			създавате сами.
		</span>
	</div>
</section>

<style>
	.features h3 {
		font-size: var(--text-md);
		letter-spacing: -0.015em;
		margin: 0;
	}
	.features p {
		margin: 0;
		font-size: var(--text-sm);
		line-height: 1.5;
	}
	/* ---- Organisations: a rosette of cells and the list it stands for ---- */
	.org {
		display: grid;
		grid-template-columns: minmax(0, 0.8fr) minmax(0, 1.2fr);
		gap: var(--s-7);
		align-items: center;
	}
	.rosette {
		width: 100%;
		max-width: 420px;
		justify-self: center;
		overflow: visible;
	}
	.rosette path {
		stroke-width: 1.2;
		stroke-linejoin: round;
	}
	.center path {
		fill: var(--surface-2);
		stroke: color-mix(in srgb, var(--brand) 50%, transparent);
	}
	.petal {
		color: var(--muted);
		cursor: default;
		transition: color var(--base) var(--ease);
	}
	.petal path {
		fill: var(--bg-elevated);
		stroke: var(--border-strong);
		transition:
			fill var(--base) var(--ease),
			stroke var(--base) var(--ease),
			transform var(--slow) var(--spring);
		transform-box: fill-box;
		transform-origin: center;
	}
	.petal.on {
		color: var(--on-brand);
	}
	.petal.on path {
		fill: var(--brand);
		stroke: var(--brand-strong);
		transform: scale(1.08);
		filter: drop-shadow(0 0 14px var(--brand-glow));
	}
	.features {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 0 var(--s-5);
	}
	.features li {
		position: relative;
		padding: var(--s-4) 0 var(--s-4) var(--s-4);
		border-top: 1px solid var(--border);
		transition: background-color var(--base) var(--ease);
	}
	.features li::before {
		content: '';
		position: absolute;
		left: 0;
		top: var(--s-4);
		bottom: var(--s-4);
		width: 2px;
		border-radius: 2px;
		background: var(--brand);
		transform: scaleY(0);
		transition: transform var(--base) var(--ease);
	}
	.features li.on::before {
		transform: none;
	}
	.features h3 {
		display: flex;
		align-items: center;
		gap: var(--s-2);
		margin-bottom: 4px;
	}
	.features h3 :global(svg) {
		flex: none;
		color: var(--brand-ink);
	}
	.org-cta {
		display: flex;
		align-items: center;
		gap: var(--s-4);
		flex-wrap: wrap;
		margin-top: var(--s-6);
	}
	@media (max-width: 1040px) {
		.org {
			grid-template-columns: 1fr;
			gap: var(--s-6);
		}
	}
	@media (max-width: 760px) {
		.rosette {
			max-width: 260px;
		}
		/* What an organisation gets: an inset grouped list. */
		.features {
			display: block;
			background: var(--bg-elevated);
			border: 1px solid var(--border);
			border-radius: var(--radius-lg);
		}
		.features li {
			padding: var(--s-4) var(--s-5);
		}
		.features li:first-child {
			border-top: 0;
		}
		.features li::before {
			display: none;
		}
		.org-cta .button {
			width: 100%;
		}
	}
</style>
