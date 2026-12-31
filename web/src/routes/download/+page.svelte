<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import CopyField from '#lib/ui/CopyField.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import {
		ALL_FILES,
		codeOf,
		FILES,
		SUMS,
		systemOf,
		VERSION,
		type System
	} from '#lib/app-release.ts';

	// The app for computers: the right file first, then what the system asks on the way.
	let system = $state<System>('windows');
	let phone = $state(false);
	let code = $state<string | null>(null);
	onMount(() => {
		const found = systemOf(navigator.userAgent, navigator.maxTouchPoints);
		phone = found === null;
		if (found) system = found;
		// The network's page links here with its code.
		code = codeOf(location.search);
	});

	const SYSTEMS: { id: System; name: string }[] = [
		{ id: 'windows', name: 'Windows' },
		{ id: 'mac', name: 'macOS' },
		{ id: 'linux', name: 'Linux' }
	];
	const joinUrl = $derived(
		code ? new URL(resolve('/join/[code]', { code }), page.url.origin).href : null
	);
	const here = $derived(new URL(page.url.pathname + page.url.search, page.url.origin).href);
</script>

<svelte:head>
	<title>Приложението за компютър · Рояк</title>
</svelte:head>

<!-- eslint-disable svelte/no-navigation-without-resolve -- the release's files, not pages of the site -->
<main class="download">
	<header class="page-head">
		<h1>Рояк за вашия компютър</h1>
		<p>
			Приложението помага, докато никой не ползва компютъра, и спира, щом някой го докосне.
			Инсталира се веднъж, без профил.
		</p>
	</header>

	{#if phone}
		<section class="card phone" data-testid="download-phone">
			<h2>На телефон не се инсталира нищо</h2>
			<p class="muted">Телефонът помага направо от браузъра.</p>
			<a class="button" href={code ? resolve('/join/[code]', { code }) : resolve('/worker')}>
				Включи телефона
			</a>
			<p class="muted">За компютъра си отворете на него тази връзка:</p>
			<CopyField value={here} label="Връзка към тази страница" />
		</section>
	{/if}

	<section class="card main" aria-labelledby="get">
		<h2 id="get" class="visually-hidden">Изтегляне</h2>
		<div class="segmented" role="radiogroup" aria-label="Система на компютъра">
			{#each SYSTEMS as s (s.id)}
				<button
					type="button"
					role="radio"
					aria-checked={system === s.id}
					onclick={() => (system = s.id)}
				>
					{s.name}
				</button>
			{/each}
		</div>

		{#if system === 'windows'}
			<div class="get">
				<a class="button lg" href={FILES.windows.url} data-testid="download-app">
					Изтегли за Windows
				</a>
				<span class="muted">Windows 10 и 11 · {FILES.windows.megabytes} MB</span>
			</div>
			<ol class="steps">
				<li>
					<strong>Отворете изтегления файл.</strong> Не са нужни права на администратор.
				</li>
				<li>
					<strong>Ако Windows покаже син прозорец</strong>, натиснете „Повече информация“ и после
					„Изпълни въпреки това“. Пита само веднъж.
				</li>
				{@render connect()}
			</ol>
		{:else if system === 'mac'}
			<div class="get">
				<a class="button lg" href={FILES.mac.url} data-testid="download-app">Изтегли за macOS</a>
				<span class="muted">macOS 12 или по-нова, Apple и Intel · {FILES.mac.megabytes} MB</span>
			</div>
			<ol class="steps">
				<li>
					<strong>Отворете изтегления файл</strong> и преместете „Рояк“ в папката „Applications“.
				</li>
				<li>
					<strong>Отворете „Рояк“.</strong> Първия път macOS ще откаже. Отворете „System Settings“ → „Privacy
					&amp; Security“ и до „Рояк“ натиснете „Open Anyway“.
				</li>
				{@render connect()}
			</ol>
		{:else}
			<ul class="files">
				<li>
					<a class="button" href={FILES.deb.url} data-testid="download-app">Изтегли .deb</a>
					<span class="muted">Ubuntu, Debian, Mint · {FILES.deb.megabytes} MB</span>
				</li>
				<li>
					<a class="button secondary" href={FILES.rpm.url}>Изтегли .rpm</a>
					<span class="muted">Fedora, openSUSE · {FILES.rpm.megabytes} MB</span>
				</li>
				<li>
					<a class="button secondary" href={FILES.appimage.url}>Изтегли AppImage</a>
					<span class="muted">Всички останали · {FILES.appimage.megabytes} MB</span>
				</li>
			</ul>
			<ol class="steps">
				<li>
					<strong>Отворете файла</strong> и изберете „Инсталирай“. За AppImage първо разрешете изпълнението
					му: десен бутон, „Свойства“, „Разреши изпълнение като програма“.
				</li>
				<li><strong>Намерете „Рояк“</strong> сред програмите и го отворете.</li>
				{@render connect()}
			</ol>
		{/if}
	</section>

	<section class="questions" aria-label="Въпроси">
		<details>
			<summary>Защо компютърът ме предупреждава?</summary>
			<p>
				Windows и macOS предупреждават за всяка програма без платен цифров подпис. Рояк още няма
				такъв. Кодът му е <a href="https://github.com/CecuTheMag/Swarm" rel="external">отворен</a>,
				а файла можете да сверите с
				<a href={SUMS} rel="external">контролните суми (SHA-256)</a>.
			</p>
		</details>
		<details>
			<summary>Как го спирам или махам?</summary>
			<p>
				„Пауза“ в приложението спира изчисленията веднага. За да го махнете, отворете „За Рояк“ →
				„Премахни“, после деинсталирайте приложението като всяко друго.
			</p>
		</details>
		<details>
			<summary>Може ли без инсталиране?</summary>
			<p>
				Да. <a href={code ? resolve('/join/[code]', { code }) : resolve('/worker')}>
					Отворете страницата за включване
				</a>
				и я оставете отворена. Приложението само прави същото без отворен браузър.
			</p>
		</details>
		<details>
			<summary>Имам цял компютърен кабинет</summary>
			<p>
				За кабинет с Windows има отделен инсталатор, който не пита нищо. Намира се в „Начало“ на
				<a href={resolve('/app')}>вашата мрежа</a>, под „Цял кабинет с Windows“.
			</p>
		</details>
		<p class="muted small">
			Версия {VERSION} · <a href={ALL_FILES} rel="external">всички файлове</a>
		</p>
	</section>
</main>

{#snippet connect()}
	{#if joinUrl}
		<li data-testid="download-join">
			<strong>В приложението изберете „Мрежа с код“</strong> и поставете тази връзка:
			<CopyField value={joinUrl} label="Връзка на мрежата" />
		</li>
	{:else}
		<li>
			<strong>Натиснете „Включи компютъра“.</strong> Имате код от училище? Изберете първо „Мрежа с код“
			и го въведете.
		</li>
	{/if}
	<li class="done">
		<Icon name="check" size={18} />
		<span>Готово. Компютърът започва да помага, когато го оставите за 5 минути.</span>
	</li>
{/snippet}

<style>
	.download {
		max-width: 760px;
		display: grid;
		gap: var(--s-5);
		align-content: start;
	}
	.card h2 {
		margin: 0;
		font-size: var(--text-lg);
	}
	.main,
	.phone {
		display: grid;
		gap: var(--s-5);
		padding: clamp(var(--s-4), 4vw, var(--s-6));
	}
	.phone {
		gap: var(--s-3);
		justify-items: start;
	}
	.phone p {
		margin: 0;
	}
	.main .segmented {
		justify-self: start;
	}
	.get {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--s-3) var(--s-4);
	}
	.files {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: var(--s-3);
	}
	.files li {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--s-2) var(--s-4);
	}
	.files .button {
		min-width: 190px;
	}
	.steps {
		margin: 0;
		padding-left: 1.4em;
		display: grid;
		gap: var(--s-4);
		max-width: 62ch;
	}
	.steps li {
		padding-left: 4px;
	}
	.steps li::marker {
		font-weight: 600;
		color: var(--brand-ink);
	}
	.steps li :global(.copy) {
		margin-top: var(--s-2);
	}
	.steps .done {
		list-style: none;
		display: flex;
		gap: 10px;
		margin-left: -1.4em;
		padding-left: 0;
		color: var(--ok);
		font-weight: 560;
	}
	.done :global(svg) {
		flex: none;
		margin-top: 3px;
	}
	.questions details {
		border-top: 1px solid var(--border);
	}
	.questions summary {
		cursor: pointer;
		padding: var(--s-4) 0;
		font-weight: 600;
	}
	.questions details p {
		margin: 0 0 var(--s-4);
		max-width: 65ch;
		color: var(--muted);
	}
	.small {
		border-top: 1px solid var(--border);
		padding-top: var(--s-4);
		margin: 0;
		font-size: var(--text-sm);
	}
</style>
