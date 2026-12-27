<script lang="ts">
	import { rail } from '#lib/ui/rail.ts';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, failureText } from '#lib/api.ts';
	import { useNetwork } from '#lib/console/networks.svelte.ts';
	import ConfirmButton from '#lib/ui/ConfirmButton.svelte';
	import CopyField from '#lib/ui/CopyField.svelte';
	import type { ApiKeyView } from '#lib/protocol/ApiKeyView.ts';
	import type { CreatedApiKey } from '#lib/protocol/CreatedApiKey.ts';

	const network = useNetwork();
	const id = $derived(page.params.id!);

	let keys = $state<ApiKeyView[]>([]);
	let label = $state('');
	let created = $state<string | null>(null);
	let error = $state<string | null>(null);

	async function load() {
		try {
			keys = await api<ApiKeyView[]>(`/api/networks/${id}/keys`);
		} catch (e) {
			error = failureText(e);
		}
	}
	$effect(() => {
		void load();
	});

	async function create(event: SubmitEvent) {
		event.preventDefault();
		error = null;
		try {
			created = (await api<CreatedApiKey>(`/api/networks/${id}/keys`, { body: { label } })).key;
			label = '';
			await load();
		} catch (e) {
			error = failureText(e);
		}
	}

	async function revoke(key: string) {
		try {
			await api(`/api/networks/${id}/keys/${key}`, { method: 'DELETE' });
			await load();
		} catch (e) {
			error = failureText(e);
		}
	}

	const origin = $derived(page.url.origin);
	const ways = $derived([
		{
			id: 'python',
			name: 'Python',
			file: 'swarm.py',
			code: `from swarm import Swarm

swarm = Swarm("${origin}", "swk_…")
job = swarm.run("pi", {"units": 16, "samples_per_unit": 1000000, "seed": 1})
print(job.wait()["pi"])`
		},
		{
			id: 'javascript',
			name: 'JavaScript',
			file: 'swarm-client.js',
			code: `import { Swarm } from './swarm-client.js';

const swarm = new Swarm('${origin}', 'swk_…');
const job = await swarm.run('pi', { units: 16, samples_per_unit: 1000000, seed: 1 });
console.log((await job.wait()).pi);`
		},
		{
			id: 'command',
			name: 'Команден ред',
			file: 'swarm.py',
			code: `python3 swarm.py login ${origin}
python3 swarm.py status
echo '{"units": 16, "samples_per_unit": 1000000, "seed": 1}' > pi.json
python3 swarm.py run pi pi.json
python3 swarm.py --help`
		},
		{
			id: 'curl',
			name: 'curl',
			file: null,
			code: `curl -X POST ${origin}/api/networks/${id}/jobs \\
  -H "Authorization: Bearer $SWARM_KEY" \\
  -H "content-type: application/json" \\
  -d '{"template":"pi","params":{"units":16,"samples_per_unit":1000000,"seed":1}}'`
		}
	]);
	let chosen = $state('python');
	const way = $derived(ways.find((w) => w.id === chosen)!);
</script>

<svelte:head>
	<title>API · {network.name} · Рояк</title>
</svelte:head>

{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

<section class="card">
	<h2>Ключове за API</h2>
	<p class="muted">
		С ключ програма пуска задачи в тази мрежа и чете резултатите им, без да влиза с профил. Хора,
		ключове, правила и устройства управлява само човек с профил.
	</p>
	<form class="create" onsubmit={create}>
		<input
			bind:value={label}
			placeholder="За какво е, напр. „Скрипт на лабораторията“"
			maxlength="80"
			required
			aria-label="Етикет на ключа"
		/>
		<button type="submit">Създай ключ</button>
	</form>
	{#if created}
		<div class="notice warn new-key" role="status">
			<div>
				<strong>Копирайте ключа сега.</strong> Показва се само веднъж.
				<CopyField value={created} label="Нов ключ за API" testid="api-key" />
			</div>
		</div>
	{/if}
	{#if keys.length > 0}
		<ul class="keys">
			{#each keys as k (k.id)}
				<li>
					<div>
						<strong>{k.label}</strong>
						<span class="muted">
							създаден {new Date(k.created_at).toLocaleDateString('bg-BG')} ·
							{k.last_used_at
								? `ползван ${new Date(k.last_used_at).toLocaleString('bg-BG')}`
								: 'неползван'}
						</span>
					</div>
					<ConfirmButton
						label="Отмени"
						confirm="Да се отмени ли ключът?"
						onconfirm={() => revoke(k.id)}
					/>
				</li>
			{/each}
		</ul>
	{/if}
</section>

<section class="card">
	<h2>Първата задача</h2>
	<fieldset class="ways">
		<legend class="visually-hidden">С какво</legend>
		{#each ways as w (w.id)}
			<label>
				<input
					type="radio"
					name="way"
					value={w.id}
					bind:group={chosen}
					class="visually-hidden"
					data-testid="way-{w.id}"
				/>
				{w.name}
			</label>
		{/each}
	</fieldset>
	{#if way.file}
		<p>
			1. Изтеглете <a href="/clients/{way.file}" rel="external" download>{way.file}</a>. Един файл е
			и не се инсталира нищо друго{way.id === 'javascript'
				? '; нужен е Node 20 или по-нов'
				: '; нужен е Python 3.9 или по-нов'}.
		</p>
		<p>2. До него запишете и пуснете:</p>
	{/if}
	<pre use:rail data-testid="first-job"><code>{way.code}</code></pre>
	{#if way.id === 'command'}
		<p class="muted note">
			Ключът се въвежда на „Key“ и не се вижда, докато го пишете. На Windows командата е <code>
				py
			</code>
			вместо <code>python3</code>.
		</p>
	{:else if way.id !== 'curl'}
		<p class="muted note">
			На мястото на <code>swk_…</code> е ключът. Не го качвайте с кода си: по-добре го четете от средата.
		</p>
	{/if}
	<p class="muted note">
		Своя програма се пише на
		<a href="https://github.com/CecuTheMag/Swarm/tree/main/sdk/rust" target="_blank" rel="noopener">
			Rust
		</a>
		или на C (<a href="/clients/swarm.h" rel="external" download>swarm.h</a>). Всичко останало е в
		<a href={resolve('/docs/api')}>програмния интерфейс</a>.
	</p>
</section>

<style>
	section + section {
		margin-top: var(--s-4);
	}
	h2 {
		font-size: var(--text-lg);
		margin: 0 0 var(--s-3);
	}
	.create {
		display: flex;
		gap: var(--s-3);
		margin: var(--s-3) 0;
	}
	.new-key > div {
		display: grid;
		gap: var(--s-2);
		width: 100%;
	}
	.keys {
		list-style: none;
		margin: var(--s-3) 0 0;
		padding: 0;
	}
	.keys li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: var(--s-3);
		padding: 12px 0;
		border-bottom: 1px solid var(--border);
	}
	.keys li:last-child {
		border-bottom: 0;
	}
	.keys li div {
		display: grid;
		min-width: 0;
	}
	.keys .muted {
		font-size: var(--text-sm);
	}
	pre {
		margin: 0;
		padding: var(--s-4);
		border-radius: var(--radius);
		background: rgb(118 118 128 / 0.1);
		overflow-x: auto;
		font-size: 13px;
	}
	section p {
		margin: 0 0 var(--s-2);
	}
	section .note {
		margin: var(--s-3) 0 0;
		font-size: var(--text-sm);
	}
	.ways {
		display: flex;
		flex-wrap: wrap;
		gap: var(--s-2);
		margin: 0 0 var(--s-4);
		padding: 0;
		border: 0;
	}
	.ways label {
		display: inline-flex;
		align-items: center;
		min-height: 44px;
		padding: 0 var(--s-4);
		border: 1px solid var(--border-strong);
		border-radius: 999px;
		cursor: pointer;
	}
	.ways label:has(:checked) {
		border-color: var(--brand);
		background: var(--brand-soft);
		font-weight: 600;
	}
	.ways label:has(:focus-visible) {
		outline: 2px solid var(--brand);
		outline-offset: 2px;
	}
	@media (max-width: 560px) {
		.create {
			flex-direction: column;
		}
	}
</style>
