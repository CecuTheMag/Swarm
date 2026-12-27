<script lang="ts">
	// One page for whoever looks after the computers (spec 0051): what it does, what it
	// cannot do, how it goes on and how it comes off.
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api } from '#lib/api.ts';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import { installCommand, installerName, nameIsEnough, removeCommand } from '#lib/console/room.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import Logo from '#lib/ui/Logo.svelte';
	import type { LabInstaller } from '#lib/protocol/LabInstaller.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);
	const view = $derived(network.view!);
	const name = $derived(installerName(view.join_code));

	let installer = $state<LabInstaller | null>(null);
	$effect(() => {
		// Without it the sheet says all but the checksum.
		api<LabInstaller>('/api/lab-installer').then(
			(i) => (installer = i),
			() => {}
		);
	});

	/** Straight under `body`, so that the print rules can keep it alone. */
	function portal(node: HTMLElement) {
		document.body.appendChild(node);
		return { destroy: () => node.remove() };
	}
</script>

<svelte:head>
	<title>Лист за администратора · {view.name} · Рояк</title>
	<!-- The timetables print sideways (app.css); this page upright. -->
	<svelte:element this={'style'}>{'@page { size: A4 portrait; margin: 12mm; }'}</svelte:element>
</svelte:head>

{#snippet sheet()}
	<article class="paper">
		<header><Logo size={26} /> <strong>Рояк за компютърен кабинет</strong> · {view.name}</header>

		<h3>Какво прави</h3>
		<p>
			Докато никой не ползва компютъра, той изчислява задачи на мрежата „{view.name}“. Щом някой
			докосне клавиатурата или мишката, спира до няколко секунди и продължава след 5 минути без
			работа. Работи и когато никой не е влязъл в Windows.
		</p>

		<h3>Какво не може</h3>
		<ul>
			<li>
				Работи с акаунта Local Service на Windows: без права на администратор и без достъп до
				личните папки на хората.
			</li>
			<li>
				Не вижда екрана, клавишите и файловете. Знае само преди колко време е имало работа и дали
				програма държи екрана включен.
			</li>
			<li>Не приема връзки отвън и не отваря портове към мрежата.</li>
		</ul>

		<h3>Какво използва и какво изпраща</h3>
		<ul>
			<li>
				Процесора и, ако може, видеокартата, с ниско предимство и до {view.max_power} % от времето. Компютърът
				харчи повече ток, отколкото ако стои без работа.
			</li>
			<li>
				Една шифрована връзка към <strong>{page.url.host}</strong>, порт 443 (WebSocket). Ако
				училището има филтър, този адрес трябва да е разрешен.
			</li>
			<li>
				Изпраща резултатите, името на компютъра, дали се ползва в момента, вида на процесора и
				видеокартата, версията си и съобщения за повреди в самата програма.
			</li>
		</ul>

		<h3>Инсталиране</h3>
		{#if nameIsEnough(page.url.host)}
			<p>
				На един компютър: пуснете <code>{name}</code> и потвърдете като администратор. На много, от скрипт
				или групова политика:
			</p>
		{:else}
			<p>Като администратор, от папката на файла, от скрипт или групова политика:</p>
		{/if}
		<pre>{installCommand(view.join_code, page.url.host)}</pre>
		<p>
			Кодът в името на файла включва компютъра в мрежата и не дава други права.
			{#if installer}
				Проверка на файла (версия {installer.version}):
			{/if}
		</p>
		{#if installer}
			<pre>certutil -hashfile "{name}" SHA256
{installer.sha256}</pre>
		{/if}

		<h3>Ако компютърът не се появи на страницата</h3>
		<p>На него, като администратор. Командата казва причината:</p>
		<pre>"C:\Program Files\Swarm Agent\swarm-agent.exe" check --machine</pre>

		<h3>Премахване</h3>
		<p>От „Приложения“ в Windows или с команда. Не остават нито файлове, нито настройки:</p>
		<pre>{removeCommand(view.join_code)}</pre>
	</article>
{/snippet}

<a class="back" href={resolve('/app/n/[id]/room', { id })}>
	<Icon name="arrow" size={14} /> Компютърен кабинет
</a>
<section class="card head">
	<h2>Лист за администратора</h2>
	<p class="muted">
		Една страница A4 за човека, който отговаря за компютрите. За файл PDF натиснете „Отпечатай“ и
		изберете „Запази като PDF“ вместо принтер.
	</p>
	<div><button onclick={() => window.print()} data-testid="print-sheet">Отпечатай</button></div>
</section>
<div class="sheet" data-testid="admin-sheet">{@render sheet()}</div>
<div class="print-root" use:portal aria-hidden="true">{@render sheet()}</div>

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
		max-width: 760px;
		padding: clamp(16px, 5%, 40px);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: #fff;
	}
	.paper {
		color: #14110b;
		font-size: 14px;
		line-height: 1.45;
	}
	header {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		font-size: 17px;
		overflow-wrap: anywhere;
	}
	h3 {
		margin: 14px 0 4px;
		font-size: 15px;
		color: inherit;
	}
	.paper p,
	.paper ul {
		margin: 0;
	}
	.paper ul {
		padding-left: 1.3em;
	}
	pre {
		margin: 6px 0;
		padding: 6px 10px;
		border: 1px solid #cfc8b4;
		border-radius: 6px;
		background: #faf7ee;
		color: inherit;
		font-size: 12px;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.paper code {
		background: none;
		color: inherit;
		overflow-wrap: anywhere;
	}
</style>
