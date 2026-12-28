<script lang="ts">
	// One job in the list: what it is, how far it got, its result in a few words, and what
	// may be done with it (stopped while it runs; put away or deleted after, spec 0038).
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api, failureText } from '#lib/api.ts';
	import { jobError } from '#lib/console/job-error.ts';
	import { isExperiment, isTexts, kindIcon, kindName } from '#lib/console/kinds.ts';
	import { can, useNetwork } from '#lib/console/networks.svelte.ts';
	import { downloadOutputs } from '#lib/console/programs.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { CodeResult } from '#lib/protocol/CodeResult.ts';
	import type { JobStatus } from '#lib/protocol/JobStatus.ts';
	import type { JobSummary } from '#lib/protocol/JobSummary.ts';
	import type { NnResult } from '#lib/protocol/NnResult.ts';
	import type { PiResult } from '#lib/protocol/PiResult.ts';
	import type { PtResult } from '#lib/protocol/PtResult.ts';
	import type { PytestResult } from '#lib/protocol/PytestResult.ts';
	import type { SwResult } from '#lib/protocol/SwResult.ts';
	import type { TtResult } from '#lib/protocol/TtResult.ts';

	let {
		job,
		check,
		onerror,
		onmoved
	}: {
		job: JobSummary;
		/** The job that ran the tests of a model's code. */
		check?: JobSummary;
		onerror: (text: string | null) => void;
		/** It was put away, taken back or deleted. */
		onmoved: (to: 'hidden' | 'list' | 'gone') => void;
	} = $props();

	const network = useNetwork();
	const id = $derived(page.params.id!);
	const admin = $derived(network.view ? can(network.view.role, 'admin') : false);
	const owner = $derived(network.view ? can(network.view.role, 'owner') : false);
	const base = $derived(`/api/networks/${id}/jobs/${job.id}`);
	const unfinished = $derived(job.status === 'queued' || job.status === 'running');
	// A job another network runs on the public one is that network's to put away.
	const mine = $derived((job.owner_network_id ?? job.network_id) === id);

	async function act(what: () => Promise<unknown>): Promise<void> {
		onerror(null);
		try {
			await what();
		} catch (e) {
			onerror(failureText(e));
		}
	}
	const hide = (hidden: boolean) =>
		act(async () => {
			await api(base, { method: 'PATCH', body: { hidden } });
			onmoved(hidden ? 'hidden' : 'list');
		});
	const remove = () =>
		act(async () => {
			await api(base, { method: 'DELETE' });
			onmoved('gone');
		});

	const statusText: Record<JobStatus, string> = {
		queued: 'чака',
		running: 'изчислява се',
		done: 'готова',
		failed: 'неуспешна'
	};
	const when = (ms: number) =>
		new Date(ms).toLocaleString('bg-BG', {
			day: 'numeric',
			month: 'long',
			hour: '2-digit',
			minute: '2-digit'
		});
	const piResult = (r: unknown) => r as PiResult;
	const ptResult = (r: unknown) => r as PtResult;
	const nnResult = (r: unknown) => r as NnResult;
	const ttResult = (r: unknown) => r as TtResult;
	const swResult = (r: unknown) => r as SwResult;
</script>

<li class="job" data-testid="job" data-job-id={job.id} data-status={job.status}>
	<div class="main">
		<span class="kind">
			<Icon name={kindIcon(job.template)} size={18} />
			{kindName(job)}
		</span>
		{#if job.owner_network_id}<span class="badge">на общата мрежа</span>{/if}
		<span
			class="badge"
			class:ok={job.status === 'done'}
			class:bad={job.status === 'failed'}
			class:live={job.status === 'running'}
		>
			{job.error === 'cancelled' ? 'спряна' : statusText[job.status]}
		</span>
		<time class="muted small" datetime={new Date(job.created_at).toISOString()}>
			{when(job.created_at)}
		</time>
	</div>
	<div class="prog">
		<div class="progress">
			<div style:width="{(100 * job.units_done) / job.units_total}%"></div>
		</div>
		<span class="muted count">{job.units_done}/{job.units_total}</span>
	</div>
	<div class="result">
		{#if job.template === 'pt'}
			<a href="{resolve('/app/n/[id]/live', { id })}?job={job.id}">На живо</a>
			{#if job.result}
				<span class="muted">
					{ptResult(job.result).width}×{ptResult(job.result).height}
				</span>
			{/if}
		{:else if job.template === 'nn'}
			<a href={resolve('/app/n/[id]/jobs/[job]', { id, job: job.id })} data-testid="sweep-link">
				Класация
			</a>
			{#if job.result && nnResult(job.result).rows.length > 0}
				<span class="muted">
					най-добра: {(nnResult(job.result).rows[0].accuracy * 100).toFixed(1)} %
				</span>
			{/if}
		{:else if job.template === 'tt'}
			<a
				href={resolve('/app/n/[id]/jobs/[job]/timetable', { id, job: job.id })}
				data-testid="timetable-link"
			>
				Разписание
			</a>
			{#if job.result}
				<span class="muted">
					{ttResult(job.result).cost.hard === 0 ? 'валидно' : 'с нарушения'} · оценка {ttResult(
						job.result
					).cost.total}
				</span>
			{/if}
		{:else if job.template === 'sw'}
			<a
				href={resolve('/app/n/[id]/jobs/[job]/alignment', { id, job: job.id })}
				data-testid="alignment-link"
			>
				Попадения
			</a>
			{#if job.result && swResult(job.result).queries[0]?.hits[0]}
				<span class="muted">
					най-близо: {swResult(job.result).queries[0].hits[0].name}
				</span>
			{/if}
		{:else if job.template === 'pytest'}
			<a
				href={resolve('/app/n/[id]/jobs/[job]/tests', { id, job: job.id })}
				data-testid="tests-link"
			>
				Тестове
			</a>
			{#if job.result}
				<span class="muted">
					решени {(job.result as unknown as PytestResult).solved} от {(
						job.result as unknown as PytestResult
					).tasks.length}
				</span>
			{/if}
		{:else if job.template === 'code'}
			<a href={resolve('/app/n/[id]/jobs/[job]/code', { id, job: job.id })} data-testid="code-link">
				Решения
			</a>
			{#if job.result}
				<span class="muted">
					{check?.result
						? `решени ${(check.result as unknown as PytestResult).solved} от ${(job.result as unknown as CodeResult).tasks.length}`
						: 'проверява се'}
				</span>
			{/if}
		{:else if job.template === 'ai' || isTexts(job)}
			<a
				href={resolve('/app/n/[id]/jobs/[job]/answers', { id, job: job.id })}
				data-testid="answers-link"
			>
				Отговори
			</a>
		{:else if job.template === 'asr'}
			<a
				href={resolve('/app/n/[id]/jobs/[job]/transcript', { id, job: job.id })}
				data-testid="transcript-link"
			>
				Препис
			</a>
		{:else if job.template === 'img'}
			<a
				href={resolve('/app/n/[id]/jobs/[job]/pictures', { id, job: job.id })}
				data-testid="pictures-link"
			>
				Галерия
			</a>
		{:else if isExperiment(job)}
			<a
				href={resolve('/app/n/[id]/jobs/[job]/experiment', { id, job: job.id })}
				data-testid="experiment-link"
			>
				Резултати
			</a>
		{:else if job.template === 'program'}
			{#if job.status === 'done'}
				<button
					class="secondary sm"
					data-testid="download"
					onclick={() => act(() => downloadOutputs(id, job.id))}
				>
					Изтегли резултатите
				</button>
			{/if}
		{:else if job.template === 'chat'}
			<!-- An agent's request through Рояк (spec 0027), a diagnosis or a summary
			     of self-healing (spec 0034): the answer went back to whoever asked. -->
			<span class="muted small">отговорът отиде при този, който пита</span>
		{:else if job.template === 'pi' && job.result}
			<span>π ≈ <strong>{piResult(job.result).pi.toFixed(6)}</strong></span>
		{/if}
		{#if jobError(job)}
			<span class="muted small" data-testid="job-error">{jobError(job)}</span>
		{/if}
	</div>
	{#if admin && unfinished}
		<ConfirmButton
			label="Спри"
			confirm="Да се спре ли задачата?"
			onconfirm={() => act(() => api(`${base}/cancel`, { body: {} }))}
			testid="stop-job"
		/>
	{:else if admin && mine}
		<div class="put">
			{#if job.hidden}
				<button class="secondary sm" onclick={() => hide(false)} data-testid="unhide-job">
					Върни
				</button>
				{#if owner}
					<ConfirmButton
						label="Изтрий"
						confirm="Завинаги?"
						onconfirm={remove}
						testid="delete-job"
					/>
				{/if}
			{:else}
				<button class="secondary sm" onclick={() => hide(true)} data-testid="hide-job">
					Скрий
				</button>
			{/if}
		</div>
	{/if}
	{#if unfinished && job.no_device && job.template === 'tt' && (network.view?.devices_online ?? 0) > 0}
		<p class="needs-more muted small" data-testid="no-device" role="status">
			Разписанието има смени, няколко еднакви стаи или най-много часове на ден за паралелка, а никое
			от включените устройства още не може да ги смята. Презаредете страницата на устройството или
			обновете програмата му.
		</p>
	{/if}
	{#if unfinished && !network.view?.public && job.quorum > (network.view?.devices_online ?? 0)}
		<div class="needs-more" data-testid="needs-more" role="status">
			<p class="muted small">
				Всяка част се проверява от {job.quorum} устройства, а на линия има {network.view
					?.devices_online ?? 0}. Включете още едно устройство или приемете получените резултати без
				втора проверка.
			</p>
			{#if admin}
				<ConfirmButton
					label="Приеми без втора проверка"
					confirm="Да се приемат ли резултатите?"
					onconfirm={() => act(() => api(`${base}/accept-unchecked`, { body: {} }))}
					testid="accept-unchecked"
				/>
			{/if}
		</div>
	{/if}
</li>

<style>
	.job {
		display: grid;
		grid-template-columns: minmax(150px, 1fr) minmax(140px, 1fr) minmax(0, 1.2fr) auto;
		gap: var(--s-4);
		/* On the first line of text: centred, a link moved as its job finished and a line was added
		   or a status wrapped, and slipped from under a click. */
		align-items: baseline;
		padding: 14px 0;
		border-bottom: 1px solid var(--border);
		font-size: var(--text-sm);
	}
	.needs-more {
		grid-column: 1 / -1;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--s-3);
	}
	.needs-more p {
		margin: 0;
		flex: 1 1 260px;
	}
	.job:last-child {
		border-bottom: 0;
	}
	.put {
		display: flex;
		gap: var(--s-2);
		justify-content: flex-end;
	}
	.main {
		display: flex;
		gap: 2px var(--s-3);
		align-items: center;
		flex-wrap: wrap;
	}
	.kind {
		display: inline-flex;
		gap: 8px;
		align-items: center;
		font-weight: 600;
	}
	.prog {
		display: flex;
		gap: var(--s-3);
		align-items: center;
	}
	.prog .progress {
		flex: 1;
	}
	.count {
		font-size: var(--text-xs);
		font-variant-numeric: tabular-nums;
	}
	.result {
		display: grid;
		gap: 2px;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.small {
		font-size: var(--text-xs);
	}
	@media (max-width: 800px) {
		.job {
			grid-template-columns: minmax(0, 1fr) auto;
			gap: var(--s-2) var(--s-3);
		}
		.prog,
		.result,
		.put {
			grid-column: 1 / -1;
		}
	}
</style>
