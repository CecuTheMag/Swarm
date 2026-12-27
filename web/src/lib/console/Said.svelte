<script lang="ts">
	// The parts of a transcript, each corrected in its place (spec 0060): what is wrong is
	// clicked, put right and saved, with its sound at hand.
	import { onDestroy, tick } from 'svelte';
	import { beforeNavigate } from '$app/navigation';
	import { api, ApiFailure, failureText } from '#lib/api.ts';
	import { clock } from '#lib/console/speech.ts';
	import {
		countOf,
		mistakeIn,
		Player,
		putRight,
		rememberedSound,
		rememberSound,
		sameRecording
	} from '#lib/console/transcript.ts';
	import { decodeFile } from '#lib/speech.ts';
	import FilePick from '#lib/ui/FilePick.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import type { AsrChunk } from '#lib/protocol/AsrChunk.ts';
	import type { SaveTranscriptEdit } from '#lib/protocol/SaveTranscriptEdit.ts';
	import type { TranscriptEdit } from '#lib/protocol/TranscriptEdit.ts';

	let {
		url,
		chunks,
		heard,
		running,
		admin,
		edits = $bindable()
	}: {
		/** The job's `transcript` address. */
		url: string;
		chunks: AsrChunk[];
		/** What the computers heard; null where nothing yet. */
		heard: (string | null)[];
		running: boolean;
		admin: boolean;
		edits: TranscriptEdit[];
	} = $props();

	const byPiece = $derived(new Map(edits.map((e) => [e.piece, e])));
	const textOf = (piece: number) => byPiece.get(piece)?.text ?? heard[piece]?.trim() ?? '';

	let open = $state<number | null>(null);
	let draft = $state('');
	let field = $state<HTMLTextAreaElement>();
	let busy = $state(false);
	let error = $state<string | null>(null);
	/** Someone else's text, saved while this one was written. */
	let theirs = $state<string | null>(null);
	let again = $state<{ wrong: string; right: string; places: number } | null>(null);
	let done = $state<string | null>(null);
	const dirty = $derived(open !== null && draft.trim() !== textOf(open));

	async function edit(piece: number) {
		if (piece === open || !(await save())) return;
		open = piece;
		draft = textOf(piece);
		theirs = null;
		done = null;
		await tick();
		field?.focus();
	}

	async function send(pieces: SaveTranscriptEdit[]): Promise<boolean> {
		busy = true;
		error = null;
		try {
			edits = await api<TranscriptEdit[]>(url, { method: 'PUT', body: { pieces } });
			return true;
		} catch (e) {
			error = failureText(e);
			if (e instanceof ApiFailure && e.status === 409) {
				edits = await api<TranscriptEdit[]>(url).catch(() => edits);
				if (open !== null) theirs = textOf(open);
			}
			return false;
		} finally {
			busy = false;
		}
	}
	const change = (piece: number, text: string | null): SaveTranscriptEdit => {
		const version = byPiece.get(piece)?.version;
		return { piece, text, ...(version === undefined ? {} : { version }) };
	};

	/** Saves the open part; false if it could not be. */
	async function save(): Promise<boolean> {
		if (open === null) return true;
		const [piece, before, after] = [open, textOf(open), draft.trim()];
		if (after !== before) {
			// Written back to what was heard is not a correction.
			const same = after === heard[piece]?.trim();
			if (!(await send([change(piece, same ? null : after)]))) return false;
			const mistake = mistakeIn(before, after);
			const places = mistake
				? chunks.reduce((n, _, i) => n + countOf(textOf(i), mistake.wrong), 0)
				: 0;
			again = mistake && places > 0 ? { ...mistake, places } : null;
		}
		open = null;
		theirs = null;
		return true;
	}
	async function next() {
		const from = open!;
		const after = chunks.findIndex((_, i) => i > from && heard[i] !== null);
		if (!(await save()) || after < 0) return;
		await edit(after);
		if (samples) play(after);
	}
	async function back(piece: number) {
		if (await send([change(piece, null)])) open = null;
	}
	async function everywhere() {
		if (!again) return;
		const { wrong, right, places } = again;
		const pieces = chunks.flatMap((_, i) =>
			countOf(textOf(i), wrong) > 0 ? [change(i, putRight(textOf(i), wrong, right))] : []
		);
		if (await send(pieces)) {
			again = null;
			done = places === 1 ? 'Сменено на още 1 място.' : `Сменено на още ${places} места.`;
		}
	}

	// The sound: from this tab if the recording was sent from it, else from the person's file.
	let samples = $state.raw<Float32Array | null>(null);
	let opening = $state(false);
	let problem = $state<string | null>(null);
	$effect(() => {
		samples ??= rememberedSound(chunks);
	});
	async function openFile(file: File) {
		problem = null;
		opening = true;
		try {
			const sound = await decodeFile(file);
			if (sameRecording(sound, chunks)) {
				rememberSound(chunks, sound);
				samples = sound;
			} else {
				problem = 'Това е друг запис. Изберете файла, от който е направен този текст.';
			}
		} catch {
			problem = 'Браузърът не може да отвори този файл.';
		} finally {
			opening = false;
		}
	}
	const player = new Player();
	let playing = $state<number | null>(null);
	function play(piece: number) {
		if (playing === piece) {
			player.stop();
			playing = null;
			return;
		}
		playing = piece;
		player.play(samples!, chunks[piece], () => (playing = null));
	}
	onDestroy(() => player.close());

	// Nothing written is lost by going elsewhere.
	beforeNavigate(({ willUnload, cancel }) => {
		if (!dirty) return;
		if (willUnload) cancel();
		else void save();
	});
</script>

{#if admin && heard.some((h) => h !== null)}
	<div class="sound">
		{#if samples}
			<p class="muted small" data-testid="sound-ready">
				Натиснете ▶ до част, за да я чуете, и текста ѝ, за да го поправите.
			</p>
		{:else}
			<p class="muted small">
				Натиснете текста на част, за да го поправите. За да чувате частите, отворете същия запис от
				вашия компютър: на сървъра вече го няма, а оттук не се изпраща никъде.
			</p>
			<label>
				<span class="muted small">Същият запис</span>
				<FilePick
					accept="audio/*,video/mp4,video/webm"
					disabled={opening}
					data-testid="same-recording"
					onchange={(e) => {
						const f = e.currentTarget.files?.[0];
						if (f) void openFile(f);
					}}
				/>
			</label>
			{#if opening}<p class="notice" role="status">Записът се отваря…</p>{/if}
			{#if problem}<p class="notice bad" role="alert">{problem}</p>{/if}
		{/if}
	</div>
{/if}
<div role="status">
	{#if again}
		<div class="notice again" data-testid="again">
			<span>
				„{again.wrong}“ има на още {again.places === 1 ? '1 място' : `${again.places} места`}. Да
				стане ли и там „{again.right}“?
			</span>
			<span class="row">
				<button class="sm" disabled={busy} onclick={everywhere} data-testid="everywhere">
					Смени навсякъде
				</button>
				<button class="secondary sm" onclick={() => (again = null)}>Не</button>
			</span>
		</div>
	{:else if done}
		<p class="notice">{done}</p>
	{/if}
</div>
{#if error && open === null}<p class="notice bad" role="alert">{error}</p>{/if}

<ol>
	{#each chunks as chunk, i (chunk.start_ms)}
		{@const edited = byPiece.get(i)}
		<li data-testid="said" data-heard={heard[i] !== null} data-edited={edited !== undefined}>
			<span class="at">
				<span class="mono muted">{clock(chunk.start_ms)}</span>
				{#if samples && heard[i] !== null}
					<button
						class="secondary listen"
						onclick={() => play(i)}
						aria-label={playing === i
							? `Спри частта от ${clock(chunk.start_ms)}`
							: `Чуй частта от ${clock(chunk.start_ms)}`}
						data-testid="listen"
					>
						<Icon name={playing === i ? 'pause' : 'play'} size={14} />
					</button>
				{/if}
			</span>
			{#if heard[i] === null}
				<span class="muted">{running ? 'преписва се…' : '—'}</span>
			{:else if open === i}
				<div class="edit">
					<textarea
						bind:this={field}
						bind:value={draft}
						maxlength="5000"
						rows={Math.max(2, Math.ceil(draft.length / 70))}
						aria-label={`Текстът от ${clock(chunk.start_ms)}`}
						data-testid="said-text"
						onkeydown={(e) => {
							if (e.key === 'Escape') open = null;
							else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) void next();
						}}></textarea>
					{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
					{#if theirs !== null}<p class="muted small" data-testid="theirs">{theirs}</p>{/if}
					<div class="row">
						<button class="sm" disabled={busy} onclick={next} data-testid="save-next">
							Запази и напред
						</button>
						<button class="secondary sm" disabled={busy} onclick={save} data-testid="save-said">
							Запази
						</button>
						<button class="secondary sm" onclick={() => (open = null)}>Откажи</button>
						{#if edited}
							<button
								class="secondary sm"
								disabled={busy}
								onclick={() => back(i)}
								data-testid="back"
							>
								Върни чутото от компютъра
							</button>
						{/if}
					</div>
				</div>
			{:else if admin}
				<button class="text" onclick={() => edit(i)} data-testid="correct">
					{textOf(i) || '(без думи)'}
				</button>
			{:else}
				<span>{textOf(i) || '(без думи)'}</span>
			{/if}
			{#if edited && open !== i}
				<span class="by muted small">
					поправено{edited.updated_by ? ` от ${edited.updated_by}` : ''}
				</span>
			{/if}
		</li>
	{/each}
</ol>

<style>
	p {
		margin: 0;
	}
	.sound {
		display: grid;
		gap: var(--s-2);
		max-width: 640px;
		margin-bottom: var(--s-4);
	}
	.again {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--s-2) var(--s-3);
		margin-bottom: var(--s-4);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-2);
	}
	ol {
		display: grid;
		gap: var(--s-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: grid;
		grid-template-columns: 6.5rem minmax(0, 1fr);
		gap: 0 var(--s-2);
		max-width: 85ch;
		line-height: 1.6;
	}
	.at {
		display: flex;
		align-items: start;
		justify-content: space-between;
		gap: var(--s-2);
		font-size: var(--text-sm);
		line-height: 1.9;
	}
	.listen {
		min-width: 36px;
		min-height: 36px;
		padding: 0;
		margin-top: -4px;
	}
	.text {
		display: block;
		width: 100%;
		min-height: 0;
		margin: -4px 0;
		padding: 4px 8px;
		border: 1px solid transparent;
		border-radius: 8px;
		background: none;
		box-shadow: none;
		color: inherit;
		font: inherit;
		line-height: inherit;
		text-align: start;
		white-space: pre-wrap;
		cursor: text;
	}
	.text:hover {
		border-color: var(--border-strong);
		background: var(--fill);
	}
	.edit {
		display: grid;
		gap: var(--s-2);
	}
	textarea {
		width: 100%;
		line-height: 1.6;
	}
	.by {
		grid-column: 2;
		padding-inline: 8px;
	}
	.small {
		font-size: var(--text-sm);
	}
	@media (max-width: 560px) {
		li {
			grid-template-columns: minmax(0, 1fr);
		}
		.at {
			justify-content: start;
		}
		.by {
			grid-column: 1;
		}
	}
</style>
