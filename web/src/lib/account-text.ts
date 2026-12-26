/** The message to send with a one-time link: the person may never have heard of the site. */
export function linkMessage(kind: 'access' | 'password', url: string, until: number): string {
	const end = new Date(until).toLocaleString('bg-BG', {
		day: 'numeric',
		month: 'long',
		hour: '2-digit',
		minute: '2-digit'
	});
	const what =
		kind === 'password'
			? 'С тази връзка задавате нова парола за Рояк'
			: 'С тази връзка си създавате профил в Рояк';
	return `${what}: ${url} Важи до ${end} и само веднъж. Не я препращайте.`;
}
