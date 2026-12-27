import type { Handle } from '@sveltejs/kit/hooks';
import { LOCALE } from '#lib/ui/language.ts';

// Every page also says it may not be framed, even by browsers that ignore the
// Content-Security-Policy's frame-ancestors (that policy is `csp` in vite.config.ts), is
// never sniffed into another type, and sends no Referer to other sites, so join and
// invite links stay on this one (spec 0016).
const HEADERS: Record<string, string> = {
	'x-frame-options': 'DENY',
	'x-content-type-options': 'nosniff',
	'referrer-policy': 'same-origin',
	// The language is the visitor's choice, kept in a cookie (spec 0049).
	vary: 'Cookie'
};

/** What app.html says in the site's language. */
const SHELL: Record<string, string> = {
	'%lang%': LOCALE.slice(0, 2),
	'%name%': 'Рояк',
	'%description%':
		'Рояк превръща телефоните и компютрите около нас в суперкомпютър: включвате се с едно докосване, без инсталиране.'
};

export const handle: Handle = async ({ event, resolve }) => {
	const response = await resolve(event, {
		transformPageChunk: ({ html }) =>
			html.replace(/%(?:lang|name|description)%/g, (place) => SHELL[place])
	});
	for (const [name, value] of Object.entries(HEADERS)) response.headers.set(name, value);
	return response;
};
