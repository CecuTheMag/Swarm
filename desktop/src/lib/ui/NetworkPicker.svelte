<script lang="ts">
	// The public network, or a network by its join code or link: the code is checked with
	// the coordinator as it is typed, which answers with the network's name.
	import Icon from '$web/lib/ui/Icon.svelte';
	import { api } from '../api';
	import { joinCode } from '../view';

	let {
		url,
		code = $bindable(null),
		ready = $bindable(true)
	}: { url: string; code?: string | null; ready?: boolean } = $props();

	let mode = $state<'public' | 'code'>(code ? 'code' : 'public');
	let text = $state(code ?? '');
	let check = $state<
		| { state: 'idle' }
		| { state: 'checking' }
		| { state: 'ok'; name: string; approval: boolean }
		| { state: 'bad'; why: string }
	>({ state: 'idle' });
	let timer: ReturnType<typeof setTimeout> | undefined;
	let asked = 0;

	$effect(() => {
		if (mode === 'public') {
			code = null;
			ready = true;
			return;
		}
		const c = joinCode(text);
		code = c;
		ready = false;
		clearTimeout(timer);
		if (!text.trim()) {
			check = { state: 'idle' };
			return;
		}
		if (!c) {
			check = { state: 'bad', why: 'Кодът е от букви и цифри, например 344tbkag7c.' };
			return;
		}
		check = { state: 'checking' };
		const n = ++asked;
		timer = setTimeout(async () => {
			try {
				const info = await api.joinInfo(url, c);
				if (n !== asked) return;
				check = { state: 'ok', ...info };
				ready = true;
			} catch (e) {
				if (n !== asked) return;
				check = {
					state: 'bad',
					why:
						e === 'unknown'
							? 'Няма мрежа с този код. Проверете го в поканата.'
							: 'Не стигаме до сървъра. Проверете връзката с интернет.'
				};
			}
		}, 350);
	});
</script>

<div class="picker">
	<div class="segmented" role="radiogroup" aria-label="Мрежа">
		<button role="radio" aria-checked={mode === 'public'} onclick={() => (mode = 'public')}
			>Общата мрежа</button
		>
		<button role="radio" aria-checked={mode === 'code'} onclick={() => (mode = 'code')}
			>Мрежа с код</button
		>
	</div>

	{#if mode === 'public'}
		<p class="small muted">
			Изчислява за всички, които пускат задачи в Рояк. Подходящо, ако нямате покана от училище или
			екип.
		</p>
	{:else}
		<input
			type="text"
			bind:value={text}
			placeholder="Код или връзка за присъединяване"
			spellcheck="false"
			autocomplete="off"
			aria-label="Код на мрежата"
		/>
		<p class="result small" aria-live="polite">
			{#if check.state === 'checking'}
				<span class="muted">Проверява…</span>
			{:else if check.state === 'ok'}
				<span class="ok"><Icon name="check" size={16} /><b>{check.name}</b></span>
				{#if check.approval}<span class="muted">
						· собственикът одобрява всеки компютър</span
					>{/if}
			{:else if check.state === 'bad'}
				<span class="bad">{check.why}</span>
			{:else}
				<span class="muted">Кодът е в поканата: частта след /join/ във връзката.</span>
			{/if}
		</p>
	{/if}
</div>

<style>
	.picker {
		display: grid;
		gap: 10px;
		justify-items: start;
	}

	input {
		width: 100%;
		max-width: 360px;
	}

	.result {
		min-height: 1.5em;
	}

	.ok {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		color: var(--ok);
	}

	.ok b {
		color: var(--text);
		font-weight: 600;
	}

	.bad {
		color: var(--bad);
	}
</style>
