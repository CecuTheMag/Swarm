<script lang="ts">
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { linkMessage } from '#lib/account-text.ts';
	import CopyField from '#lib/ui/CopyField.svelte';
	import type { OneTimeLink } from '#lib/protocol/OneTimeLink.ts';

	// A link for one person, shown once, with a message to send (spec 0044).
	let { link }: { link: OneTimeLink } = $props();
	const url = $derived(
		new URL(
			link.kind === 'password'
				? resolve('/password/[token]', { token: link.token })
				: resolve('/invite/[token]', { token: link.token }),
			page.url.origin
		).href
	);
	const message = $derived(linkMessage(link.kind, url, link.expires_at));
	const mail = $derived(
		`mailto:${encodeURIComponent(link.email)}?subject=${encodeURIComponent(
			link.kind === 'password' ? 'Нова парола за Рояк' : 'Достъп до Рояк'
		)}&body=${encodeURIComponent(message)}`
	);
</script>

<div class="notice link" data-testid="one-time-link" data-url={url}>
	<p>
		<strong>
			{link.kind === 'password' ? 'Връзка за нова парола' : 'Покана за нов профил'} за {link.email}
		</strong>
		Показва се само сега. Който я отвори, влиза като този човек, затова я пратете само на този имейл или
		лично.
	</p>
	<CopyField value={message} label="Съобщение с връзката" testid="one-time-message" />
	<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- opens the mail program -->
	<a class="button secondary sm" href={mail}>Напиши имейл</a>
</div>

<style>
	.link {
		display: grid;
		gap: var(--s-3);
		justify-items: start;
	}
	.link > :global(.copy) {
		width: 100%;
	}
	p {
		margin: 0;
	}
	strong {
		display: block;
	}
</style>
