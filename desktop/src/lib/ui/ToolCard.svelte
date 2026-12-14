<script lang="ts">
	// One tool call of the agent: what it does in words, its diff or output, and, while it
	// waits, „Разреши“ and „Откажи“; once written, „Върни“.
	import Icon, { type IconName } from '$web/lib/ui/Icon.svelte';
	import { type Before, type CallView, type ToolCall, diff } from '../coder';
	import { duration } from '../view';

	let {
		call,
		view,
		change,
		onanswer,
		onundo
	}: {
		call: ToolCall;
		view: CallView | undefined;
		change: Before | undefined;
		onanswer: (ok: boolean) => void;
		onundo: () => void;
	} = $props();

	const args = $derived.by(() => {
		try {
			return JSON.parse(call.function.arguments || '{}') as Record<string, string>;
		} catch {
			return {} as Record<string, string>;
		}
	});
	const name = $derived(call.function.name);
	const status = $derived(view?.state ?? 'stopped');
	const before = $derived((view?.result?.before as Before | undefined) ?? undefined);

	const what = $derived.by((): { icon: IconName; text: string; mono?: string } => {
		switch (name) {
			case 'list_files':
				return { icon: 'grid', text: args.path ? 'Разглежда' : 'Разглежда файловете', mono: args.path };
			case 'read_file':
				return {
					icon: 'eye',
					text: 'Чете',
					mono: `${args.path}${args.start_line ? `:${args.start_line}–${args.end_line ?? ''}` : ''}`
				};
			case 'write_file':
				return { icon: 'code', text: before && before.text !== null ? 'Пренаписва' : 'Създава', mono: args.path };
			case 'edit_file':
				return { icon: 'code', text: 'Редактира', mono: args.path };
			case 'search':
				return { icon: 'eye', text: 'Търси', mono: args.query };
			case 'run_command':
				return { icon: 'bolt', text: 'Пуска', mono: args.command };
		}
		return { icon: 'chip', text: name };
	});

	const lines = $derived.by(() => {
		if (name === 'write_file') return diff(before?.text ?? '', args.content ?? '');
		if (name === 'edit_file') return diff(args.old_text ?? '', args.new_text ?? '');
		return null;
	});
	const added = $derived(lines?.filter((l) => l.kind === '+').length ?? 0);
	const removed = $derived(lines?.filter((l) => l.kind === '-').length ?? 0);

	const output = $derived.by(() => {
		const r = view?.result;
		if (!r) return null;
		if (name === 'run_command') return String(r.output ?? '');
		if (name === 'read_file' || name === 'search') return String(r.text ?? '');
		if (name === 'list_files') return (r.files as string[]).join('\n');
		return null;
	});
	const code = $derived(view?.result?.code as number | null | undefined);
	const writes = $derived(name === 'write_file' || name === 'edit_file');
	// Changes and commands show themselves; reading stays folded.
	let open = $state<boolean | null>(null);
	const shown = $derived(open ?? (status === 'asking' || writes || name === 'run_command'));
</script>

<div class="call {status}" class:writes>
	<button class="plain head" onclick={() => (open = !shown)} aria-expanded={shown}>
		<Icon name={what.icon} size={15} />
		<span class="verb">{what.text}</span>
		{#if what.mono}<code class="target">{what.mono}</code>{/if}
		<span class="meta small">
			{#if lines && (added || removed)}<span class="plus">+{added}</span><span class="minus">−{removed}</span>{/if}
			{#if status === 'running'}<span class="spin" aria-label="Работи"></span>{/if}
			{#if status === 'asking'}<span class="badge live">чака разрешение</span>{/if}
			{#if status === 'refused'}<span class="badge">отказано</span>{/if}
			{#if status === 'stopped'}<span class="badge">спряно</span>{/if}
			{#if status === 'failed'}<span class="badge bad">грешка</span>{/if}
			{#if name === 'run_command' && status === 'done'}
				<span class="badge" class:ok={code === 0} class:bad={code !== 0}
					>{view?.result?.timed_out ? 'изтече времето' : `код ${code}`}</span
				>
			{/if}
			{#if change?.undone}<span class="badge">върнато</span>{/if}
			{#if view?.millis !== undefined && status !== 'asking'}<span class="tnum">{duration(view.millis)}</span>{/if}
		</span>
	</button>

	{#if shown}
		<div class="body">
			{#if view?.error}<p class="err small">{view.error}</p>{/if}
			{#if lines}
				<pre class="diff">{#each lines as l, i (i)}<span class="l {l.kind === '+' ? 'add' : l.kind === '-' ? 'del' : ''}"><i>{l.kind}</i>{l.text}
</span>{/each}</pre>
			{:else if output !== null}
				<pre class="out selectable">{output || '(няма изход)'}</pre>
			{/if}
		</div>
	{/if}

	{#if status === 'asking'}
		<div class="ask">
			<span class="small muted">
				{name === 'run_command'
					? 'Командата ще се изпълни в папката на проекта с вашите права.'
					: 'Файлът ще се промени; можете да върнете промяната после.'}
			</span>
			<div class="buttons">
				<button class="sm secondary" onclick={() => onanswer(false)}>Откажи</button>
				<button class="sm" onclick={() => onanswer(true)}>Разреши</button>
			</div>
		</div>
	{:else if writes && status === 'done' && change && !change.undone}
		<div class="undo">
			<button class="sm ghost" onclick={onundo}><Icon name="arrow" size={14} />Върни промяната</button>
		</div>
	{/if}
</div>

<style>
	.call {
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--bg-elevated);
		overflow: hidden;
	}

	.call.asking {
		border-color: color-mix(in srgb, var(--brand) 60%, transparent);
		box-shadow: 0 0 0 3px var(--brand-soft);
	}

	.head {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		padding: 8px 12px;
		text-align: left;
		color: var(--muted);
		font-size: var(--ui-small);
	}

	.head:hover {
		background: var(--fill);
	}

	.verb {
		color: var(--text);
		font-weight: 560;
		flex: none;
	}

	.target {
		font-family: var(--font-mono);
		font-size: 0.78rem;
		color: var(--text);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		min-width: 0;
	}

	.meta {
		margin-left: auto;
		display: flex;
		align-items: center;
		gap: 8px;
		flex: none;
	}

	.meta .badge {
		padding: 1px 8px;
		font-size: 0.72rem;
	}

	.plus {
		color: var(--ok);
		font-family: var(--font-mono);
	}

	.minus {
		color: var(--bad);
		font-family: var(--font-mono);
	}

	.spin {
		width: 12px;
		height: 12px;
		border-radius: 50%;
		border: 2px solid var(--fill-strong);
		border-top-color: var(--brand);
		animation: spin 0.8s linear infinite;
	}

	@keyframes spin {
		to {
			transform: rotate(1turn);
		}
	}

	.body {
		border-top: 1px solid var(--border);
	}

	pre {
		margin: 0;
		max-height: 320px;
		overflow: auto;
		padding: 10px 12px;
		font-family: var(--font-mono);
		font-size: 0.75rem;
		line-height: 1.55;
		background: var(--bg);
		white-space: pre;
	}

	.diff .l {
		display: block;
		padding-right: 12px;
	}

	.diff i {
		display: inline-block;
		width: 1.4em;
		font-style: normal;
		color: var(--faint);
		user-select: none;
	}

	.diff .add {
		background: var(--ok-soft);
	}

	.diff .del {
		background: var(--bad-soft);
	}

	.err {
		padding: 8px 12px;
		color: var(--bad);
	}

	.ask,
	.undo {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		padding: 8px 12px;
		border-top: 1px solid var(--border);
	}

	.undo {
		justify-content: flex-end;
		padding: 4px 8px;
	}

	.undo :global(svg) {
		transform: scaleX(-1);
	}

	.buttons {
		display: flex;
		gap: 6px;
		flex: none;
	}
</style>
