<script lang="ts">
	import { kindIcon, kindName } from '#lib/console/kinds.ts';
	import { onDestroy } from 'svelte';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { renderSVG } from 'uqr';
	import { LiveDashboard } from '#lib/dashboard/live.svelte.ts';
	import SwarmMap from '#lib/dashboard/SwarmMap.svelte';
	import { caughtDevices, sortedJobs, unitsPerSecond } from '#lib/dashboard/state.ts';
	import { api, failureText } from '#lib/api.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { flags } from '#lib/flags.svelte.ts';
	import CopyField from '#lib/ui/CopyField.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { NetworkView } from '#lib/protocol/NetworkView.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);

	// This network's live events (members only).
	let live = $state<LiveDashboard | null>(null);
	$effect(() => {
		const l = new LiveDashboard(undefined, `/ws/networks/${id}/live`);
		l.start();
		live = l;
		return () => l.stop();
	});
	onDestroy(() => live?.stop());

	const view = $derived(network.view!);
	const workers = $derived(live ? Object.values(live.state.workers) : []);
	const caught = $derived(live ? caughtDevices(live.state, live.now) : []);
	const rate = $derived(live ? unitsPerSecond(live.state, live.now) : 0);
	const jobs = $derived(live ? sortedJobs(live.state) : []);
	const running = $derived(jobs.find((j) => j.status === 'running' || j.status === 'queued'));

	const joinUrl = $derived(
		new URL(
			view.public ? resolve('/worker') : resolve('/join/[code]', { code: view.join_code }),
			page.url.origin
		).href
	);
	const qr = $derived(renderSVG(joinUrl, { ecc: 'M', border: 2 }));

	// What people come for (spec 0043), each a short page of its own.
	const wishes = $derived([
		{
			href: resolve('/app/n/[id]/start/timetable', { id }),
			icon: 'school' as const,
			title: 'Направи разписание',
			text: 'За цяло училище, без съвпадения',
			show: true
		},
		{
			href: resolve('/app/n/[id]/start/recording', { id }),
			icon: 'mic' as const,
			title: 'Превърни запис в текст',
			text: 'Урок или среща, с времена и субтитри',
			show: !view.public && flags.on('ai_jobs')
		},
		{
			href: resolve('/app/n/[id]/start/texts', { id }),
			icon: 'chip' as const,
			title: 'Обработи текстове с ИИ',
			text: 'Обобщение, превод, поправка',
			show: flags.on('ai_jobs')
		},
		{
			href: resolve('/app/n/[id]/start/experiment', { id }),
			icon: 'atom' as const,
			title: 'Направи опит',
			text: 'Епидемия, махало, магнит и още, с много настройки',
			show: !view.public
		},
		{
			href: resolve('/app/n/[id]/start/protein', { id }),
			icon: 'dna' as const,
			title: 'Познай белтъка',
			text: 'Кой е, на кое животно прилича и какво се е променило',
			show: true
		},
		{
			href: '#add',
			icon: 'phone' as const,
			title: 'Добави компютри',
			text: 'С код или връзка, за минута',
			show: true
		}
	]);
	void flags.load();

	let error = $state<string | null>(null);
	async function togglePause() {
		error = null;
		try {
			network.set(
				await api<NetworkView>(`/api/networks/${id}`, {
					method: 'PATCH',
					body: { paused: !view.paused }
				})
			);
		} catch (e) {
			error = failureText(e);
		}
	}
</script>

<svelte:head>
	<title>{view.name} · Рояк</title>
</svelte:head>

{#if can(view.role, 'admin')}
	<nav class="wishes" aria-label="Какво искате да направите?">
		<h2>Какво искате да направите?</h2>
		{#each wishes.filter((w) => w.show) as w (w.href)}
			<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolved above, or a place on this page -->
			<a class="card wish" href={w.href} data-testid="wish">
				<span class="tile"><Icon name={w.icon} size={24} /></span>
				<span>
					<strong>{w.title}</strong>
					<span class="muted">{w.text}</span>
				</span>
			</a>
		{/each}
	</nav>
{/if}

<div class="grid-2">
	<section class="card live-card">
		<div class="row">
			<h2>На живо</h2>
			<a class="button secondary sm" href={resolve('/app/n/[id]/live', { id })}>
				<Icon name="image" size={16} /> Цял екран
			</a>
		</div>
		<div class="stats">
			<div class="stat">
				<div class="value" data-testid="overview-online">{workers.length}</div>
				<div class="label">устройства на линия</div>
			</div>
			<div class="stat">
				<div class="value">{rate.toFixed(rate < 10 ? 1 : 0)}</div>
				<div class="label">части в секунда</div>
			</div>
			<div class="stat">
				<div class="value">{view.devices_total}</div>
				<div class="label">устройства общо</div>
			</div>
		</div>
		{#if workers.length > 0 || caught.length > 0}
			<SwarmMap {workers} {caught} />
		{:else}
			<div class="empty">
				<Icon name="phone" size={28} />
				<p>Още няма включени устройства. Отворете връзката за включване на телефон или компютър.</p>
			</div>
		{/if}
		{#if running}
			<a class="job" href={resolve('/app/n/[id]/jobs', { id })}>
				<span>
					<Icon name={kindIcon(running.template)} size={16} />
					{kindName(running)}
				</span>
				<div class="progress">
					<div style:width="{(100 * running.units_done) / running.units_total}%"></div>
				</div>
				<span class="muted">{Math.round((100 * running.units_done) / running.units_total)} %</span>
			</a>
		{/if}
		{#if can(view.role, 'admin')}
			<div class="row actions">
				<button
					class={view.paused ? '' : 'secondary'}
					onclick={togglePause}
					data-testid="pause-network"
				>
					<Icon name={view.paused ? 'power' : 'pause'} size={16} />
					{view.paused ? 'Пусни мрежата' : 'Пауза на мрежата'}
				</button>
				<a class="button secondary" href={resolve('/app/n/[id]/jobs', { id })}>Нова задача</a>
			</div>
		{/if}
		{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
	</section>

	<section class="card add" id="add">
		<h2>Добави компютри и телефони</h2>
		<p class="muted">
			Сканирайте кода с телефон или отворете връзката на компютър. Устройството се включва в тази
			мрежа{view.join_mode === 'approval' ? ' и чака вашето одобрение' : ''}.
		</p>
		<!-- The SVG is generated locally from this network's own link. -->
		<div
			class="qr"
			role="img"
			aria-label="QR код на връзката за включване"
			data-testid="join-qr"
			data-url={joinUrl}
		>
			<!-- eslint-disable-next-line svelte/no-at-html-tags -->
			{@html qr}
		</div>
		<CopyField value={joinUrl} label="Връзка за включване" testid="join-link" />
		<!-- eslint-disable svelte/no-navigation-without-resolve -- resolve() builds the path; only a query is added -->
		<a
			class="button secondary sm poster"
			href={`${resolve('/download')}${view.public ? '' : `?code=${view.join_code}`}`}
			data-testid="to-download"
		>
			Приложение за компютър
		</a>
		<!-- eslint-enable svelte/no-navigation-without-resolve -->
		<a class="button secondary sm poster" href={resolve('/app/n/[id]/poster', { id })}>
			Плакат за вратата на кабинета
		</a>
		{#if !view.public}
			<p class="muted small">
				Без камера (компютри в кабинет): отворете <code>{page.url.host}/join</code> и въведете кода
				<code data-testid="join-code">{view.join_code}</code>. Можете да смените връзката в
				„Правила“.
			</p>
			<a
				class="button secondary sm poster"
				href={resolve('/app/n/[id]/room', { id })}
				data-testid="to-room"
			>
				Цял кабинет с Windows
			</a>
		{/if}
	</section>
</div>

<style>
	.wishes {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr));
		gap: var(--s-3);
		margin-bottom: var(--s-5);
	}
	.wishes h2 {
		grid-column: 1 / -1;
	}
	.wish {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: var(--s-4);
		align-items: center;
		color: var(--text);
		text-decoration: none;
		transition: border-color var(--fast) var(--ease);
	}
	@media (hover: hover) {
		.wish:hover {
			border-color: var(--brand);
		}
	}
	.wish strong,
	.wish .muted {
		display: block;
	}
	.wish .muted {
		font-size: var(--text-sm);
	}
	.tile {
		display: inline-grid;
		place-items: center;
		width: 48px;
		height: 55.4px;
		clip-path: var(--hex);
		background: var(--brand-soft);
		color: var(--brand-ink);
	}
	/* Reached from „Добави компютри“: below the bar that stays on top. */
	#add {
		scroll-margin-top: 130px;
	}
	.grid-2 {
		display: grid;
		grid-template-columns: minmax(0, 1.5fr) minmax(0, 1fr);
		gap: var(--s-4);
		align-items: start;
	}
	h2 {
		font-size: var(--text-lg);
		margin: 0;
	}
	.live-card,
	.add {
		display: grid;
		gap: var(--s-4);
	}
	.row {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: var(--s-3);
		flex-wrap: wrap;
	}
	.actions {
		justify-content: flex-start;
	}
	.stats {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: var(--s-3);
	}
	.empty {
		display: grid;
		justify-items: center;
		gap: var(--s-2);
		padding: var(--s-6) var(--s-4);
		text-align: center;
		color: var(--faint);
		border: 1px dashed var(--border-strong);
		border-radius: var(--radius);
	}
	.empty p {
		margin: 0;
		max-width: 36ch;
	}
	.job {
		display: grid;
		grid-template-columns: auto 1fr auto;
		align-items: center;
		gap: var(--s-3);
		color: var(--text);
		text-decoration: none;
		font-size: var(--text-sm);
		font-weight: 600;
	}
	.job span:first-child {
		display: inline-flex;
		gap: 6px;
		align-items: center;
	}
	.poster {
		justify-self: start;
	}
	.qr {
		width: min(220px, 100%);
		justify-self: center;
		background: #fff;
		border-radius: var(--radius);
		line-height: 0;
		padding: 4px;
	}
	.qr :global(svg) {
		width: 100%;
		height: auto;
	}
	.small {
		font-size: var(--text-xs);
		margin: 0;
	}
	@media (max-width: 1000px) {
		.grid-2 {
			grid-template-columns: minmax(0, 1fr);
		}
	}
</style>
