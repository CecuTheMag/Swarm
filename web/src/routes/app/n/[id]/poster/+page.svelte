<script lang="ts">
	// A poster for the classroom door (spec 0045): one A4 page with the network's QR code.
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { renderSVG } from 'uqr';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import Logo from '#lib/ui/Logo.svelte';

	const network = useNetwork();
	const id = $derived(page.params.id!);
	const view = $derived(network.view!);
	const joinUrl = $derived(
		new URL(
			view.public ? resolve('/worker') : resolve('/join/[code]', { code: view.join_code }),
			page.url.origin
		).href
	);
	// Read from across a room and through a plastic pocket: a quarter of it may be lost.
	const qr = $derived(renderSVG(joinUrl, { ecc: 'Q', border: 2 }));

	/** Straight under `body`, so that the print rules can keep it alone. */
	function portal(node: HTMLElement) {
		document.body.appendChild(node);
		return { destroy: () => node.remove() };
	}
</script>

<svelte:head>
	<title>Плакат · {view.name} · Рояк</title>
	<!-- The timetables print sideways (app.css); this page upright. -->
	<svelte:element this={'style'}>{'@page { size: A4 portrait; margin: 12mm; }'}</svelte:element>
</svelte:head>

{#snippet poster()}
	<div class="poster">
		<div class="brand"><Logo size={36} /> Рояк</div>
		<p class="title">Помогни с устройството си</p>
		<p class="net">{view.name}</p>
		<!-- The SVG is generated locally from this network's own link. -->
		<div
			class="qr"
			role="img"
			aria-label="QR код на връзката за включване"
			data-testid="poster-qr"
			data-url={joinUrl}
		>
			<!-- eslint-disable-next-line svelte/no-at-html-tags -->
			{@html qr}
		</div>
		<ol>
			<li>Сканирай кода с камерата на телефона.</li>
			<li>Натисни „Включи се“.</li>
			<li>Остави страницата отворена. Спираш, когато поискаш.</li>
		</ol>
		<p class="address">
			{#if view.public}
				На компютър отвори <strong>{page.url.host}/worker</strong>
			{:else}
				На компютър отвори <strong>{page.url.host}/join</strong> и въведи
				<strong class="code">{view.join_code}</strong>
			{/if}
		</p>
		<p class="calm">Без инсталиране и без профил. Страницата не вижда файловете и снимките ти.</p>
	</div>
{/snippet}

<a class="back" href={resolve('/app/n/[id]', { id })}><Icon name="arrow" size={14} /> Начало</a>
<section class="card head">
	<h2>Плакат за вратата на кабинета</h2>
	<p class="muted">
		Една страница A4. За файл PDF натиснете „Отпечатай“ и изберете „Запази като PDF“ вместо принтер.
		{#if !view.public}Ако смените връзката в „Правила“, отпечатайте нов: старият спира да важи.{/if}
	</p>
	<div>
		<button onclick={() => window.print()} data-testid="print-poster">Отпечатай</button>
	</div>
</section>
<div class="sheet" data-testid="poster">{@render poster()}</div>
<div class="print-root" use:portal aria-hidden="true">{@render poster()}</div>

<style>
	.back {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		margin-bottom: var(--s-3);
		font-size: var(--text-sm);
		text-decoration: none;
	}
	.back :global(svg) {
		transform: rotate(180deg);
	}
	.head {
		display: grid;
		gap: var(--s-3);
		margin-bottom: var(--s-4);
	}
	h2,
	.head p {
		margin: 0;
	}
	h2 {
		font-size: var(--text-lg);
	}
	.sheet {
		max-width: 560px;
		padding: 5%;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: #fff;
		container-type: inline-size;
	}
	.print-root {
		container-type: inline-size;
	}
	/* Sized by the paper's width, so the screen shows what the printer prints. */
	.poster {
		display: grid;
		justify-items: center;
		gap: 2.6cqw;
		color: #14110b;
		text-align: center;
		line-height: 1.3;
	}
	.poster p {
		margin: 0;
	}
	.brand {
		display: flex;
		align-items: center;
		gap: 1.5cqw;
		font-size: 4cqw;
		font-weight: 700;
	}
	.title {
		font-size: 7.4cqw;
		font-weight: 760;
		letter-spacing: -0.02em;
		line-height: 1.1;
	}
	.net {
		font-size: 4.6cqw;
		overflow-wrap: anywhere;
	}
	.qr {
		width: 54cqw;
		line-height: 0;
	}
	.qr :global(svg) {
		width: 100%;
		height: auto;
	}
	ol {
		margin: 0;
		padding-left: 1.4em;
		font-size: 3.7cqw;
		text-align: left;
	}
	li {
		padding: 0.5cqw 0;
	}
	.address {
		font-size: 3.4cqw;
		overflow-wrap: anywhere;
	}
	.code {
		font-family: var(--mono, ui-monospace, monospace);
		letter-spacing: 0.06em;
	}
	.calm {
		font-size: 2.8cqw;
		color: #55503f;
	}
</style>
