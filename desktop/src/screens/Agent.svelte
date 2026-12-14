<script lang="ts">
	import { onMount, tick } from 'svelte';
	import Icon from '$web/lib/ui/Icon.svelte';
	import Logo from '$web/lib/ui/Logo.svelte';
	import ToolCard from '../lib/ui/ToolCard.svelte';
	import { account } from '../lib/account.svelte';
	import { coder } from '../lib/coder.svelte';
	import { pickFolder } from '../lib/api';
	import { markdown } from '../lib/markdown';
	import { type Mode } from '../lib/coder';
	import { duration, num, when } from '../lib/view';

	let { go }: { go: (screen: 'account') => void } = $props();

	let text = $state('');
	let log = $state<HTMLElement>();
	let input = $state<HTMLTextAreaElement>();
	let showChanges = $state(false);
	let now = $state(Date.now());

	const net = $derived(account.chosen);
	const conv = $derived(coder.current);
	const ready = $derived(
		!!account.session && !!net && !net.public && account.canAct && !!coder.project && !!coder.model
	);
	const changed = $derived.by(() => {
		const files = new Map<string, boolean>();
		for (const c of conv?.changes ?? []) if (!c.undone) files.set(c.path, c.text === null);
		return [...files];
	});
	const name = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;

	onMount(() => {
		coder.load();
		const t = setInterval(() => (now = Date.now()), 500);
		return () => clearInterval(t);
	});

	$effect(() => {
		void net?.id;
		coder.loadModels();
	});

	// Follows the conversation while it grows, unless the person scrolled up to read.
	let stick = true;
	$effect(() => {
		void conv?.messages.length;
		void Object.values(conv?.calls ?? {}).map((c) => c.state);
		void coder.thinkingSince;
		void coder.streaming.length;
		void coder.thinking.length;
		tick().then(() => {
			if (log && stick) log.scrollTop = log.scrollHeight;
		});
	});
	function scrolled() {
		if (log) stick = log.scrollHeight - log.scrollTop - log.clientHeight < 80;
	}

	async function send(e?: Event) {
		e?.preventDefault();
		const t = text;
		if (!t.trim() || coder.busy || !ready) return;
		text = '';
		stick = true;
		await coder.send(t);
		input?.focus();
	}

	function key(e: KeyboardEvent) {
		if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) send(e);
		if (e.key === 'Escape' && coder.busy) coder.stop();
	}

	async function addFolder() {
		const p = await pickFolder();
		if (p) await coder.addProject(p);
	}

	const MODES: { id: Mode; label: string; hint: string }[] = [
		{ id: 'ask', label: 'Питай', hint: 'Пита преди всяка промяна и команда' },
		{ id: 'edits', label: 'Редакции', hint: 'Променя файлове сам, пита за команди' },
		{ id: 'auto', label: 'Авто', hint: 'Прави всичко сам' }
	];

	const EXAMPLES = [
		'Разгледай проекта и ми кажи какво прави.',
		'Напиши функция, която проверява дали число е просто, и тестове за нея, и ги пусни.',
		'Пусни тестовете и поправи това, което не минава.'
	];
</script>

<div class="agent">
	<aside class="convs" aria-label="Разговори">
		<div class="convs-head">
			<span>Разговори</span>
			<button class="plain icon-btn" onclick={() => coder.newConversation()} title="Нов разговор" disabled={coder.busy}>
				<Icon name="close" size={16} />
			</button>
		</div>
		<ul>
			{#each coder.mine as c (c.id)}
				<li class:on={conv?.id === c.id}>
					<button class="plain item" onclick={() => coder.open(c.id)} disabled={coder.busy}>
						<span class="t">{c.title}</span>
						<span class="d small">{when(c.updated)}</span>
					</button>
					<button class="plain del" title="Изтрий разговора" onclick={() => coder.remove(c.id)} disabled={coder.busy}>
						<Icon name="close" size={13} />
					</button>
				</li>
			{:else}
				<li class="none small">Разговорите за този проект ще са тук.</li>
			{/each}
		</ul>
	</aside>

	<section class="main">
		<header class="bar">
			<div class="group">
				<select
					class="project"
					value={coder.project ?? ''}
					onchange={(e) => coder.setProject((e.target as HTMLSelectElement).value)}
					aria-label="Проект"
					disabled={coder.busy || !coder.projects.length}
				>
					{#if !coder.projects.length}<option value="">Няма проект</option>{/if}
					{#each coder.projects as p (p)}<option value={p}>{name(p)}</option>{/each}
				</select>
				<button class="sm ghost" onclick={addFolder} disabled={coder.busy} title="Добави папка">
					<Icon name="grid" size={15} />Папка
				</button>
			</div>
			<div class="group">
				<button
					class="sm secondary"
					class:active={showChanges}
					onclick={() => (showChanges = !showChanges)}
					disabled={!changed.length}
					title="Променени файлове"
				>
					<Icon name="code" size={15} /><span class="tnum">{changed.length}</span>
				</button>
			</div>
		</header>

		<div class="body">
			<div class="log" bind:this={log} onscroll={scrolled}>
				{#if !account.session}
					<div class="gate">
						<Logo size={44} />
						<h2>Агент, който пише код с изчислителната мощ на мрежата ви</h2>
						<p class="muted">Влезте с профила си. Агентът работи с езиковия модел на компютрите в мрежата на училището или екипа.</p>
						<button onclick={() => go('account')}>Вход</button>
					</div>
				{:else if !net || net.public}
					<div class="gate">
						<h2>Изберете мрежата на училището или екипа</h2>
						<p class="muted">В общата мрежа агентът не работи: въпросите и кодът ви щяха да стигат до компютри на непознати.</p>
						<button onclick={() => go('account')}>Мрежи</button>
					</div>
				{:else if !account.canAct}
					<div class="gate">
						<h2>Само за администратори</h2>
						<p class="muted">Наблюдател сте в „{net.name}“. Агентът използва устройствата на мрежата, затова е за администраторите и собственика ѝ.</p>
					</div>
				{:else if !coder.projects.length}
					<div class="gate">
						<h2>Изберете папката на проекта</h2>
						<p class="muted">Агентът чете и пише само в нея. Може да е празна папка за нов проект.</p>
						<button onclick={addFolder}><Icon name="grid" size={16} />Избери папка</button>
					</div>
				{:else if coder.models === null}
					<div class="gate"><p class="muted">Търси модел в мрежата…</p></div>
				{:else if !coder.models.length}
					<div class="gate">
						<h2>Няма компютър с модел в „{net.name}“</h2>
						<p class="muted">
							Агентът мисли с езиков модел на компютрите в мрежата. Включете поне един компютър с
							модела: <code>swarm-agent install --join {net.join_code} --model …</code>
						</p>
						<button class="secondary" onclick={() => coder.loadModels()}>Провери отново</button>
					</div>
				{:else if !conv}
					<div class="gate start">
						<Logo size={44} />
						<h2>Какво да направим в „{name(coder.project ?? '')}“?</h2>
						<p class="muted small">
							Моделът {coder.model} работи на компютрите на „{net.name}“. Файловете и командите остават на този компютър.
						</p>
						<div class="examples">
							{#each EXAMPLES as ex (ex)}
								<button class="plain example" onclick={() => ((text = ex), input?.focus())}>{ex}</button>
							{/each}
						</div>
					</div>
				{:else}
					<div class="thread">
						{#each conv.messages as m, i (i)}
							{#if m.role === 'user'}
								<div class="user selectable">{m.content}</div>
							{:else if m.role === 'assistant'}
								<div class="assistant">
									{#if m.content}<div class="md selectable">{@html markdown(m.content)}</div>{/if}
									{#each m.tool_calls ?? [] as c (c.id)}
										{@const v = conv.calls[c.id]}
										<ToolCard
											call={c}
											view={v}
											change={v?.change !== undefined ? conv.changes[v.change] : undefined}
											onanswer={(ok) => coder.answer(c.id, ok)}
											onundo={() => coder.undoCall(c.id)}
										/>
									{/each}
									{#if conv.turns[i] && m.content}
										<span class="turn small tnum">
											{conv.model} · {duration(conv.turns[i].millis)}{#if conv.turns[i].tokensPerSecond}
												· {num(conv.turns[i].tokensPerSecond!, 1)} токена/с{/if}
										</span>
									{/if}
								</div>
							{/if}
						{/each}
						{#if coder.thinkingSince}
							{#if coder.streaming}
								<!-- The answer as the device writes it (spec 0033). -->
								<div class="assistant live" aria-live="polite">
									<div class="md selectable">{@html markdown(coder.streaming)}<span class="caret" aria-hidden="true"></span></div>
								</div>
							{:else}
								<div class="thinking" aria-live="polite">
									<span class="hex" aria-hidden="true"></span>
									{coder.thinking ? 'Моделът обмисля…' : 'Моделът мисли на компютрите на мрежата…'}
									<span class="tnum">{duration(Math.max(0, now - coder.thinkingSince))}</span>
									{#if !coder.thinking && now - coder.thinkingSince > 30_000 && conv.messages.length < 3}
										<span class="muted small">Първият отговор зарежда разговора в паметта на устройството и отнема по-дълго.</span>
									{/if}
								</div>
								{#if coder.thinking}
									<p class="thought small">{coder.thinking.slice(-280)}</p>
								{/if}
							{/if}
						{/if}
					</div>
				{/if}
				{#if coder.error}
					<p class="notice bad" role="alert"><Icon name="alert" size={18} />{coder.error}</p>
				{/if}
			</div>

			{#if showChanges && changed.length}
				<aside class="changes" aria-label="Променени файлове">
					<div class="changes-head">
						<b>Променени файлове</b>
						<button class="sm ghost" onclick={() => coder.undoAll()} disabled={coder.busy}>Върни всичко</button>
					</div>
					<ul>
						{#each changed as [path, created] (path)}
							<li><code>{path}</code>{#if created}<span class="badge ok">нов</span>{/if}</li>
						{/each}
					</ul>
				</aside>
			{/if}
		</div>

		<form class="composer" onsubmit={send}>
			<textarea
				bind:this={input}
				bind:value={text}
				onkeydown={key}
				rows="2"
				placeholder={ready ? 'Опишете какво да направи агентът…' : 'Агентът още не е готов'}
				disabled={!ready}
			></textarea>
			<div class="tools">
				{#if coder.models?.length}
					<select bind:value={coder.model} aria-label="Модел" disabled={coder.busy} title="Модел">
						{#each coder.models as m (m)}<option value={m}>{m}</option>{/each}
					</select>
				{/if}
				<div class="segmented" role="radiogroup" aria-label="Режим">
					{#each MODES as m (m.id)}
						<button type="button" role="radio" aria-checked={coder.mode === m.id} title={m.hint} onclick={() => coder.setMode(m.id)}
							>{m.label}</button
						>
					{/each}
				</div>
				<span class="hint small">{MODES.find((m) => m.id === coder.mode)?.hint}</span>
				{#if coder.busy}
					<button type="button" class="secondary stop" onclick={() => coder.stop()} title="Спри (Esc)">
						<span class="sq" aria-hidden="true"></span>Спри
					</button>
				{:else}
					<button type="submit" class="send" disabled={!ready || !text.trim()} title="Изпрати (Enter)">
						<Icon name="arrow" size={18} />
					</button>
				{/if}
			</div>
		</form>
	</section>
</div>

<style>
	.agent {
		display: grid;
		grid-template-columns: 228px 1fr;
		height: 100vh;
	}

	.convs {
		display: flex;
		flex-direction: column;
		border-right: 1px solid var(--border);
		padding: 48px 8px 12px;
		min-height: 0;
	}

	.convs-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 0 8px 8px;
		font-size: var(--ui-small);
		font-weight: 600;
		color: var(--muted);
	}

	.icon-btn {
		display: grid;
		place-items: center;
		width: 26px;
		height: 26px;
		border-radius: 6px;
		color: var(--muted);
	}

	.icon-btn :global(svg) {
		transform: rotate(45deg);
	}

	.icon-btn:hover {
		background: var(--fill);
		color: var(--text);
	}

	.convs ul {
		list-style: none;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		display: grid;
		gap: 1px;
		align-content: start;
	}

	.convs li {
		position: relative;
		border-radius: 8px;
	}

	.convs li.on {
		background: var(--fill-strong);
	}

	.convs li:not(.on):hover {
		background: var(--fill);
	}

	.item {
		display: grid;
		width: 100%;
		padding: 7px 28px 7px 10px;
		text-align: left;
	}

	.item .t {
		font-size: var(--ui-small);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.item .d {
		color: var(--faint);
		font-size: 0.72rem;
	}

	.del {
		position: absolute;
		right: 6px;
		top: 50%;
		transform: translateY(-50%);
		opacity: 0;
		color: var(--faint);
		padding: 4px;
	}

	.convs li:hover .del {
		opacity: 1;
	}

	.none {
		padding: 8px 10px;
		color: var(--faint);
	}

	.main {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
	}

	.bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		padding: 40px 20px 10px;
		border-bottom: 1px solid var(--border);
		position: relative;
		z-index: 11;
		flex-wrap: wrap;
	}

	.group {
		display: flex;
		align-items: center;
		gap: 8px;
	}

	.bar select {
		min-height: 30px;
		padding: 4px 28px 4px 10px;
		font-size: var(--ui-small);
		max-width: 220px;
	}

	.project {
		font-weight: 600;
	}

	.bar .active {
		border-color: color-mix(in srgb, var(--brand) 60%, transparent);
	}

	.body {
		flex: 1;
		display: flex;
		min-height: 0;
	}

	.log {
		flex: 1;
		overflow-y: auto;
		padding: 24px 0 16px;
		min-width: 0;
	}

	.thread,
	.log > .notice {
		max-width: 780px;
		margin: 0 auto;
		padding: 0 28px;
	}

	.thread {
		display: grid;
		gap: 18px;
	}

	.log > .notice {
		margin-top: 16px;
	}

	.user {
		justify-self: end;
		max-width: 85%;
		padding: 10px 14px;
		border-radius: 14px 14px 4px 14px;
		background: var(--fill-strong);
		white-space: pre-wrap;
	}

	.assistant {
		display: grid;
		gap: 10px;
	}

	.md :global(p) {
		margin: 0 0 8px;
		line-height: 1.6;
	}

	.md :global(p:last-child) {
		margin-bottom: 0;
	}

	.md :global(code) {
		font-family: var(--font-mono);
		font-size: 0.85em;
		padding: 1px 5px;
		border-radius: 5px;
		background: var(--fill-strong);
	}

	.md :global(pre) {
		margin: 8px 0;
		padding: 12px 14px;
		border-radius: 10px;
		background: var(--bg-elevated);
		border: 1px solid var(--border);
		overflow-x: auto;
		font-size: 0.8rem;
		line-height: 1.55;
	}

	.md :global(pre code) {
		padding: 0;
		background: none;
	}

	.md :global(ul),
	.md :global(ol) {
		margin: 0 0 8px;
		padding-left: 22px;
	}

	.md :global(h4) {
		margin: 12px 0 6px;
		font-size: 1rem;
	}

	.turn {
		color: var(--faint);
	}

	.thinking {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 10px;
		color: var(--muted);
		font-size: var(--ui-small);
	}

	.thought {
		color: var(--faint);
		font-style: italic;
		line-height: 1.45;
		max-width: 70ch;
		overflow-wrap: anywhere;
		margin-top: -8px;
	}

	/* The point where the next words will appear. */
	.caret {
		display: inline-block;
		width: 0.5em;
		height: 1.05em;
		margin-left: 2px;
		vertical-align: -0.15em;
		border-radius: 2px;
		background: var(--brand);
		animation: blink 1s steps(2, start) infinite;
	}

	@keyframes blink {
		to {
			visibility: hidden;
		}
	}

	.hex {
		width: 14px;
		height: 16px;
		clip-path: var(--hex);
		background: var(--brand);
		animation: pulse-hex 1.2s var(--ease-in-out) infinite alternate;
	}

	@keyframes pulse-hex {
		from {
			opacity: 0.35;
			transform: scale(0.85);
		}
		to {
			opacity: 1;
			transform: scale(1);
		}
	}

	.gate {
		display: grid;
		justify-items: center;
		text-align: center;
		gap: 12px;
		max-width: 520px;
		margin: 8vh auto 0;
		padding: 0 24px;
	}

	.gate h2 {
		font-size: 1.375rem;
		text-wrap: balance;
	}

	.gate code {
		font-family: var(--font-mono);
		font-size: 0.8em;
		padding: 1px 5px;
		border-radius: 5px;
		background: var(--fill-strong);
		user-select: text;
	}

	.examples {
		display: grid;
		gap: 8px;
		width: 100%;
		margin-top: 12px;
	}

	.example {
		padding: 10px 14px;
		border-radius: 10px;
		border: 1px solid var(--border);
		text-align: left;
		color: var(--muted);
		font-size: var(--ui-small);
		transition:
			border-color var(--fast) var(--ease),
			color var(--fast) var(--ease);
	}

	.example:hover {
		border-color: color-mix(in srgb, var(--brand) 50%, var(--border));
		color: var(--text);
	}

	.changes {
		width: 260px;
		flex: none;
		border-left: 1px solid var(--border);
		padding: 16px;
		overflow-y: auto;
	}

	.changes-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin-bottom: 8px;
		font-size: var(--ui-small);
	}

	.changes ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 6px;
	}

	.changes li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
	}

	.changes code {
		font-family: var(--font-mono);
		font-size: 0.75rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.changes .badge {
		padding: 0 6px;
		font-size: 0.7rem;
	}

	.composer {
		display: grid;
		gap: 6px;
		max-width: 780px;
		width: calc(100% - 56px);
		margin: 0 auto 18px;
		padding: 12px 10px 8px 16px;
		border-radius: 16px;
		background: var(--bg-elevated);
		border: 1px solid var(--border-strong);
		box-shadow: var(--shadow-sm);
		transition:
			border-color var(--fast) var(--ease),
			box-shadow var(--fast) var(--ease);
	}

	.composer:focus-within {
		border-color: color-mix(in srgb, var(--brand) 60%, var(--border-strong));
		box-shadow: 0 0 0 4px var(--brand-soft);
	}

	.composer textarea {
		resize: none;
		border: 0;
		border-radius: 0;
		box-shadow: none;
		background: transparent;
		font: inherit;
		font-size: var(--ui-body);
		color: var(--text);
		max-height: 220px;
		field-sizing: content;
		min-height: 48px;
		padding: 0;
	}

	.composer textarea:focus,
	.composer textarea:focus-visible {
		outline: none;
		border: 0;
		box-shadow: none;
	}

	.tools {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}

	.tools select {
		min-height: 28px;
		padding: 2px 26px 2px 10px;
		font-size: 0.75rem;
		max-width: 200px;
		border-color: var(--border);
		background-color: var(--fill);
	}

	.tools .segmented {
		flex: none;
		padding: 2px;
	}

	.tools .segmented button {
		min-height: 24px;
		padding: 2px 10px;
		font-size: 0.75rem;
	}

	.hint {
		color: var(--faint);
		font-size: 0.72rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		min-width: 0;
	}

	.send,
	.stop {
		margin-left: auto;
		flex: none;
		min-height: 34px;
		padding: 6px 12px;
	}

	.send {
		width: 40px;
		padding: 0;
	}

	.stop {
		gap: 8px;
	}

	.send :global(svg) {
		transform: rotate(-90deg);
	}

	.sq {
		width: 10px;
		height: 10px;
		border-radius: 2px;
		background: currentColor;
	}
</style>
