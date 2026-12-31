<script lang="ts">
	import { deviceTitle } from '#lib/device-name.ts';
	// A computer room, from the installer to the last computer (spec 0051).
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { ApiFailure, api, failureText } from '#lib/api.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import {
		expectedCount,
		inOrder,
		installCommand,
		installerName,
		nameIsEnough,
		roomText
	} from '#lib/console/room.ts';
	import { bytesText } from '#lib/console/storage.ts';
	import CopyField from '#lib/ui/CopyField.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { DeviceView } from '#lib/protocol/DeviceView.ts';
	import type { LabInstaller } from '#lib/protocol/LabInstaller.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);
	const view = $derived(network.view!);
	const admin = $derived(can(view.role, 'admin'));

	let installer = $state<LabInstaller | 'none' | null>(null);
	let devices = $state<DeviceView[] | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		api<LabInstaller>('/api/lab-installer').then(
			(i) => (installer = i),
			(e) => {
				if (e instanceof ApiFailure && e.status === 404) installer = 'none';
				else error = failureText(e);
			}
		);
	});

	async function load() {
		try {
			devices = await api<DeviceView[]>(`/api/networks/${id}/devices`);
			error = null;
		} catch (e) {
			error = failureText(e);
		}
	}
	// Computers appear while they are being installed.
	$effect(() => {
		void load();
		const timer = setInterval(load, 3000);
		return () => clearInterval(timer);
	});

	const latest = $derived(installer && installer !== 'none' ? installer.version : null);
	const computers = $derived(inOrder(devices ?? [], latest));
	const helped = $derived(
		computers.filter((c) => !['fine', 'fresh', 'resting'].includes(c.state)).length
	);

	// How many there should be: a note of this browser's, for whoever goes round the room.
	const KEY = $derived(`swarm-room-${id}`);
	let typed = $state('');
	$effect(() => {
		try {
			typed = localStorage.getItem(KEY) ?? '';
		} catch {
			typed = '';
		}
	});
	const expected = $derived(expectedCount(typed));
	function keep() {
		try {
			if (expected) localStorage.setItem(KEY, String(expected));
			else localStorage.removeItem(KEY);
		} catch {
			// Not kept: private window.
		}
	}

	async function approve(device: DeviceView) {
		try {
			await api(`/api/networks/${id}/devices/${device.id}`, {
				method: 'PATCH',
				body: { approve: true }
			});
			await load();
		} catch (e) {
			error = failureText(e);
		}
	}
</script>

<svelte:head>
	<title>Компютърен кабинет · {view.name} · Рояк</title>
</svelte:head>

<a class="back" href={resolve('/app/n/[id]', { id })}><Icon name="arrow" size={14} /> Начало</a>

<div class="grid">
	<section class="card">
		<h2>Компютърен кабинет с Windows</h2>
		<p class="muted">
			Инсталира се веднъж на всеки компютър, от администратор. След това компютърът помага сам,
			когато никой не го ползва, и без някой да е влязъл в него.
		</p>
		{#if installer === null}
			<p class="muted">Зареждане…</p>
		{:else if installer === 'none'}
			<p class="notice" data-testid="no-installer">
				Инсталаторът за цял кабинет още не е качен на този сайт. Дотогава сложете обикновеното
				приложение на всеки компютър: не иска администратор.
			</p>
			<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolve() builds the path; only a query is added -->
			<a class="button" href={`${resolve('/download')}?code=${view.join_code}`}>
				Приложение за компютър
			</a>
		{:else}
			<ol class="steps">
				<li>
					<strong>Изтеглете файла.</strong> Един и същ е за всички компютри. Кодът на мрежата е в
					името му, затова не го преименувайте.
					<!-- eslint-disable svelte/no-navigation-without-resolve -- the coordinator's file, not a page -->
					<a
						class="button"
						href="/api/lab-installer/{installerName(view.join_code)}"
						download={installerName(view.join_code)}
						data-testid="lab-download"
					>
						Изтегли за Windows ({bytesText(installer.size)})
					</a>
					<!-- eslint-enable svelte/no-navigation-without-resolve -->
				</li>
				{#if nameIsEnough(page.url.host)}
					<li>
						<strong>Пуснете го на всеки компютър</strong>, например от флашка, и потвърдете като
						администратор. Няма въпроси за попълване.
					</li>
				{/if}
				<li>
					<strong>
						{nameIsEnough(page.url.host) ? 'Или за много компютри наведнъж' : 'Инсталирайте'}
					</strong>, с тази команда като администратор, от папката на файла:
					<CopyField
						value={installCommand(view.join_code, page.url.host)}
						label="Команда за тиха инсталация"
						testid="lab-command"
					/>
				</li>
			</ol>
			<details>
				<summary>Проверка на файла</summary>
				<p class="muted small">
					Версия {installer.version}. Файлът още няма цифров подпис и Windows ще предупреди за това.
					Сравнете контролната му сума (SHA-256) с тази:
				</p>
				<CopyField value={installer.sha256} label="SHA-256 на файла" testid="lab-sha" />
			</details>
		{/if}
		<a class="button secondary sm sheet" href={resolve('/app/n/[id]/room/sheet', { id })}>
			Лист за администратора
		</a>
	</section>

	<section class="card">
		<div class="row">
			<h2>Компютрите</h2>
			<label class="expected">
				Очаквам
				<input
					inputmode="numeric"
					maxlength="4"
					bind:value={typed}
					onchange={keep}
					data-testid="room-expected"
				/>
			</label>
		</div>
		{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
		{#if devices === null}
			<p class="muted">Зареждане…</p>
		{:else}
			<div role="status" data-testid="room-count">
				<p class="count">
					{#if expected}
						{computers.length} от {expected}
					{:else}
						{computers.length}
					{/if}
				</p>
				<p class="muted">
					{#if computers.length === 0}
						Първият компютър ще се появи тук до минута след инсталирането.
					{:else if helped > 0}
						{helped === 1 ? '1 има нужда от вас' : `${helped} имат нужда от вас`}
					{:else if expected && computers.length < expected}
						Дотук всичко е наред.
					{:else}
						Всичко е наред.
					{/if}
				</p>
			</div>
			{#if expected}
				<div class="progress">
					<div style:width="{Math.min(100, (100 * computers.length) / expected)}%"></div>
				</div>
			{/if}
			<ul class="computers">
				{#each computers as { device, state } (device.id)}
					{@const text = roomText(state)}
					<li data-testid="room-computer" data-state={state}>
						<span>
							<strong>{deviceTitle(device) ?? 'Компютър без име'}</strong>
							<span
								class="badge"
								class:ok={state === 'fine' || state === 'fresh' || state === 'resting'}
							>
								{text.label}
							</span>
						</span>
						{#if text.help}<span class="muted small">{text.help}</span>{/if}
						{#if state === 'waiting' && admin}
							<button class="sm" onclick={() => approve(device)}>Одобри</button>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
	</section>
</div>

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
	.grid {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: var(--s-4);
		align-items: start;
	}
	.card {
		display: grid;
		gap: var(--s-4);
	}
	h2,
	p {
		margin: 0;
	}
	h2 {
		font-size: var(--text-lg);
	}
	.steps {
		display: grid;
		gap: var(--s-4);
		margin: 0;
		padding-left: 1.4em;
	}
	.steps .button {
		display: flex;
		width: fit-content;
		max-width: 100%;
		margin-top: var(--s-3);
	}
	.steps :global(.copy) {
		margin-top: var(--s-3);
	}
	details p {
		margin: var(--s-3) 0;
	}
	summary {
		cursor: pointer;
	}
	.sheet {
		justify-self: start;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		align-items: center;
		gap: var(--s-3);
	}
	.expected {
		display: flex;
		align-items: center;
		gap: var(--s-2);
		font-size: var(--text-sm);
	}
	.expected input {
		width: 5em;
	}
	.count {
		font-size: var(--text-2xl, 2rem);
		font-weight: 700;
	}
	.computers {
		display: grid;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.computers li {
		display: grid;
		justify-items: start;
		gap: var(--s-1, 4px);
		padding: var(--s-3) 0;
		border-top: 1px solid var(--border);
	}
	.computers li > span:first-child {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--s-2);
		overflow-wrap: anywhere;
	}
	.small {
		font-size: var(--text-sm);
	}
	@media (max-width: 1000px) {
		.grid {
			grid-template-columns: minmax(0, 1fr);
		}
	}
</style>
