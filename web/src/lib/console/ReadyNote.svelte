<script lang="ts">
	// Whether a job can run, and how long it will take (spec 0043): before it is started
	// (`template`), or while it waits (`job`). Asked again every few seconds, so a computer
	// that joins is seen at once.
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText } from '#lib/api.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { goodText, obstacleText } from '#lib/console/ready.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { NetworkView } from '#lib/protocol/NetworkView.ts';
	import type { Ready } from '#lib/protocol/Ready.ts';

	let {
		template,
		model,
		iterations,
		job,
		parts,
		which,
		waits,
		single = $bindable(false)
	}: {
		template?: string;
		model?: string;
		iterations?: number;
		/** A job that is there; nothing is said once nothing stands in its way. */
		job?: string;
		/** How many parts it has, once known. */
		parts?: number;
		/** Which computers can, when the connected ones cannot. */
		which: string;
		/** What happens if it is started now, when it does not wait for as long as it takes. */
		waits?: string;
		/** Chosen here when one computer is all there is: no second check (quorum 1). */
		single?: boolean;
	} = $props();

	const network = useNetwork();
	const id = $derived(page.params.id!);
	const query = $derived(
		job
			? `job=${job}`
			: [
					`template=${template}`,
					model && `model=${encodeURIComponent(model)}`,
					iterations && `iterations=${iterations}`
				]
					.filter(Boolean)
					.join('&')
	);

	let ready = $state<Ready | null>(null);
	$effect(() => {
		const path = `/api/networks/${id}/ready?${query}`;
		let current = true;
		// A failed question leaves the last answer: the page itself reports a lost server.
		const ask = () =>
			api<Ready>(path).then(
				(r) => current && (ready = r),
				() => {}
			);
		void ask();
		const timer = setInterval(ask, 4000);
		return () => {
			current = false;
			clearInterval(timer);
		};
	});
	const obstacle = $derived(ready && obstacleText(ready));
	/** One is there and more are needed: it may do without them, if the person says so. */
	const alone = $derived(ready?.obstacle === 'too_few' && ready.able > 0);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);
	// Another computer came: the check is back, whatever was chosen without it.
	$effect(() => {
		if (ready && !alone) single = false;
	});

	async function acceptUnchecked() {
		error = null;
		try {
			await api(`/api/networks/${id}/jobs/${job}/accept-unchecked`, { body: {} });
		} catch (e) {
			error = failureText(e);
		}
	}

	let error = $state<string | null>(null);
	async function unpause() {
		error = null;
		try {
			network.set(
				await api<NetworkView>(`/api/networks/${id}`, { method: 'PATCH', body: { paused: false } })
			);
			ready = await api<Ready>(`/api/networks/${id}/ready?${query}`);
		} catch (e) {
			error = failureText(e);
		}
	}
</script>

{#if ready && (obstacle || !job)}
	<div
		class="note"
		class:wait={obstacle}
		role="status"
		data-testid="ready"
		data-obstacle={ready.obstacle ?? 'none'}
	>
		<Icon name={obstacle ? 'info' : 'check'} size={20} />
		<div>
			{#if obstacle}
				<p><strong>{obstacle.text}</strong></p>
				{#if obstacle.way === 'which' || ready.obstacle === 'none_connected'}
					<p class="muted">{which}</p>
				{/if}
				{#if alone && admin && !network.view?.public}
					{#if job}
						<ConfirmButton
							label="Приеми готовото без втора проверка"
							confirm="Да се приеме ли?"
							onconfirm={acceptUnchecked}
							testid="accept-unchecked"
						/>
					{:else}
						<label class="single">
							<input type="checkbox" bind:checked={single} data-testid="single" />
							<span>
								Изчисли я без втора проверка, само с {ready.able === 1
									? 'този компютър'
									: 'включените'}
							</span>
						</label>
					{/if}
				{/if}
				{#if !job && !single}
					<p class="muted">
						{waits ?? 'Можете да пуснете задачата и сега: ще започне сама, щом стане възможно.'}
					</p>
				{/if}
				{#if obstacle.way === 'unpause'}
					{#if admin}
						<button type="button" class="secondary sm" onclick={unpause}>Пусни мрежата</button>
					{/if}
				{:else if obstacle.way === 'hours'}
					<a class="button secondary sm" href={resolve('/app/n/[id]/rules', { id })}>
						Часове на работа
					</a>
				{:else}
					<a class="button secondary sm" href="{resolve('/app/n/[id]', { id })}#add">
						Добави компютри
					</a>
				{/if}
			{:else if parts}
				<p>{goodText(ready, parts)}</p>
			{:else}
				<p>
					{ready.able === 1 ? 'Готов е 1 компютър.' : `Готови са ${ready.able} компютъра.`}
				</p>
			{/if}
			{#if error}<p class="bad" role="alert">{error}</p>{/if}
		</div>
	</div>
{/if}

<style>
	.note {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: var(--s-3);
		padding: var(--s-3) var(--s-4);
		border-radius: var(--radius);
		background: var(--fill);
		color: var(--text);
	}
	.note > :global(svg) {
		margin-top: 2px;
		color: var(--ok);
	}
	.note.wait {
		background: var(--brand-soft);
	}
	.note.wait > :global(svg) {
		color: var(--brand-ink);
	}
	.note div {
		display: grid;
		gap: var(--s-2);
		justify-items: start;
	}
	p {
		margin: 0;
	}
	.single {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: var(--s-2);
		align-items: center;
		min-height: 44px;
		cursor: pointer;
	}
</style>
