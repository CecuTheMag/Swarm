<script lang="ts">
	import FilePick from '#lib/ui/FilePick.svelte';
	import { untrack } from 'svelte';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { api } from '#lib/api.ts';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import type { ProgramSummary } from '#lib/protocol/ProgramSummary.ts';
	import { encodeArgs, parseInputs } from '#lib/console/programs.ts';
	import { flags } from '#lib/flags.svelte.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);

	// The network's own program (spec 0012).
	let programs = $state<ProgramSummary[]>([]);
	$effect(() => {
		api<ProgramSummary[]>(`/api/networks/${id}/programs`).then(
			(p) => {
				programs = p;
				// The choice shown is the one used: the newest program until another is picked.
				if (!p.some((x) => x.id === untrack(() => programId))) programId = p[0]?.id ?? '';
			},
			() => (programs = [])
		);
	});
	let programId = $state('');
	const program = $derived(programs.find((p) => p.id === programId) ?? programs[0]);
	let inputMode = $state<'count' | 'file'>('count');
	let count = $state(100);
	let args = $state('');
	let argsHex = $state(false);
	let inputsFile = $state<File | null>(null);
	let quorum = $state(2);
	let onPublic = $state(false);
	const canGoPublic = $derived(
		program?.review === 'approved' && !network.view?.public && flags.on('public_programs')
	);
	void flags.load();

	/** The body of a program job, from the form. */
	export async function job() {
		if (!program) throw new Error('Първо качете програма в раздел „Програми“.');
		const params =
			inputMode === 'count'
				? { program: program.id, count, args: encodeArgs(args, argsHex) }
				: { program: program.id, inputs: parseInputs((await inputsFile?.text()) ?? '') };
		const publicJob = canGoPublic && onPublic;
		return {
			template: 'program',
			params,
			...(publicJob ? { public: true } : network.view?.public ? {} : { quorum })
		};
	}
</script>

{#if programs.length === 0}
	<p class="muted">
		Първо качете програма в раздел <a href={resolve('/app/n/[id]/programs', { id })}>
			„Програми“
		</a>.
	</p>
{:else}
	<p class="muted">
		Вашата програма изчислява всяка част на отделно устройство; резултатите се теглят като файл.
	</p>
	<div class="fields">
		<label>
			Програма
			<select bind:value={programId} data-testid="job-program">
				{#each programs as p (p.id)}
					<option value={p.id}>{p.name}</option>
				{/each}
			</select>
		</label>
		{#if !(canGoPublic && onPublic) && !network.view?.public}
			<label>
				Проверка
				<select bind:value={quorum} data-testid="job-quorum">
					<option value={1}>1 резултат (вярвам на устройствата)</option>
					<option value={2}>2 съвпадащи резултата</option>
					<option value={3}>3 съвпадащи резултата</option>
				</select>
			</label>
		{/if}
	</div>
	<div class="segmented stack-sm" role="group" aria-label="Входове">
		<button
			type="button"
			aria-pressed={inputMode === 'count'}
			onclick={() => (inputMode = 'count')}
		>
			Брой части
		</button>
		<button
			type="button"
			aria-pressed={inputMode === 'file'}
			onclick={() => (inputMode = 'file')}
			data-testid="inputs-file-mode"
		>
			Входове от файл
		</button>
	</div>
	{#if inputMode === 'count'}
		<p class="muted small">
			Част <em>i</em> получава числото <em>i</em> (4 байта) и общите аргументи.
		</p>
		<div class="fields">
			<label>
				Части <input type="number" min="1" max="20000" bind:value={count} data-testid="job-count" />
			</label>
			<label>
				Общи аргументи <input
					bind:value={args}
					placeholder={argsHex ? '40420f0000000000' : 'текст'}
				/>
			</label>
			<label class="check">
				<input type="checkbox" bind:checked={argsHex} /> шестнадесетично
			</label>
		</div>
	{:else}
		<p class="muted small">По един вход на ред (текст) или JSON масив от низове в base64.</p>
		<label>
			Файл с входове
			<FilePick
				required
				data-testid="job-inputs"
				onchange={(e) => (inputsFile = e.currentTarget.files?.[0] ?? null)}
			/>
		</label>
	{/if}
	{#if canGoPublic}
		<label class="check">
			<input type="checkbox" bind:checked={onPublic} data-testid="job-public" />
			На общата мрежа: програмата е одобрена и може да се изчислява от всички доброволци
		</label>
	{/if}
{/if}
