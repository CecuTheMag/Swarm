<script lang="ts">
	// „Какво отне“ (spec 0066): under a job or a team run, what its computers worked.
	import { api } from '#lib/api.ts';
	import { elapsedMs, spanText } from '#lib/console/took.ts';
	import { rail } from '#lib/ui/rail.ts';
	import type { Effort } from '#lib/protocol/Effort.ts';

	let { of }: { /** The address of the job or the run. */ of: string } = $props();

	let effort = $state<Effort | null>(null);
	$effect(() => {
		const path = `${of}/effort`;
		let current = true;
		effort = null;
		// A failed question leaves the last answer: the page itself says what is wrong.
		const ask = () =>
			api<Effort>(path).then(
				(e) => current && (effort = e),
				() => {}
			);
		void ask();
		const timer = setInterval(() => {
			if (effort && effort.finished_at === null) void ask();
		}, 5000);
		return () => {
			current = false;
			clearInterval(timer);
		};
	});
	const elapsed = $derived(effort && elapsedMs(effort));
</script>

{#if effort && effort.answers > 0}
	<section class="card" data-testid="took">
		<h3>{effort.finished_at === null ? 'Какво отне досега' : 'Какво отне'}</h3>
		<dl>
			{#if elapsed !== null}
				<div>
					<dt>Време</dt>
					<dd>{spanText(elapsed)}</dd>
				</div>
			{/if}
			<div>
				<dt>Работа на всички компютри</dt>
				<dd data-testid="took-work">{spanText(effort.work_ms)}</dd>
			</div>
			<div>
				<dt>Компютри</dt>
				<dd>{effort.computers}</dd>
			</div>
			<div>
				<dt>Отговори</dt>
				<dd>{effort.answers.toLocaleString('bg-BG')}</dd>
			</div>
		</dl>
		<p class="muted">
			Рояк не взема пари за задачите. Струват само тока на компютрите, докато работят.
			{#if effort.answers > effort.parts && effort.complete}
				Частите са {effort.parts.toLocaleString('bg-BG')}, а отговорите са повече, защото една и
				съща част се дава на няколко компютъра и отговорите им се сравняват.
			{/if}
		</p>
		{#if !effort.complete}
			<p class="notice">
				Старите части на тази задача са изтрити по правилото на мрежата, затова числата са само за
				останалите.
			</p>
		{/if}
		{#if effort.by_computer.length > 0}
			<details>
				<summary>Кой компютър колко работи</summary>
				<div class="table-wrap" use:rail>
					<table>
						<thead>
							<tr>
								<th scope="col">Компютър</th>
								<th scope="col" class="num">Отговори</th>
								<th scope="col" class="num">Работа</th>
							</tr>
						</thead>
						<tbody>
							{#each effort.by_computer as c, i (i)}
								<tr>
									<td>{c.name || 'без име'}</td>
									<td class="num">{c.answers.toLocaleString('bg-BG')}</td>
									<td class="num">{spanText(c.work_ms)}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			</details>
		{/if}
	</section>
{/if}

<style>
	.card {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: var(--s-3);
		margin-top: var(--s-4);
	}
	h3,
	p,
	dl,
	dd {
		margin: 0;
	}
	dl {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
		gap: var(--s-3) var(--s-4);
	}
	dt {
		color: var(--muted);
		font-size: var(--text-sm);
	}
	dd {
		font-size: var(--text-lg);
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
	p {
		max-width: 70ch;
		font-size: var(--text-sm);
	}
	summary {
		min-height: 44px;
		display: flex;
		align-items: center;
		cursor: pointer;
	}
	summary::before {
		content: '▸';
		margin-right: var(--s-2);
	}
	details[open] summary::before {
		content: '▾';
	}
	.num {
		text-align: right;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
</style>
