import { LOCALE } from '#lib/ui/language.ts';
import type { RequestHandler } from './$types';

const icon = (file: string, sizes: string, purpose?: string) => ({
	src: `/${file}`,
	sizes,
	type: 'image/png',
	...(purpose && { purpose })
});

/** How the site looks as an app on a phone's home screen, in the visitor's language. */
const MANIFEST = JSON.stringify({
	name: 'Рояк',
	short_name: 'Рояк',
	description:
		'Суперкомпютър от устройствата около нас: включвате се с едно докосване, без инсталиране.',
	lang: LOCALE.slice(0, 2),
	start_url: '/',
	scope: '/',
	display: 'standalone',
	background_color: '#f5f5f7',
	theme_color: '#f5f5f7',
	icons: [
		icon('icon-192.png', '192x192'),
		icon('icon-512.png', '512x512'),
		icon('icon-maskable-512.png', '512x512', 'maskable')
	],
	shortcuts: [
		{ name: 'Включи се', url: '/worker', icons: [{ src: '/icon-192.png', sizes: '192x192' }] },
		{ name: 'Включи се с код', url: '/join' }
	]
});

export const GET: RequestHandler = () =>
	new Response(MANIFEST, { headers: { 'content-type': 'application/manifest+json' } });
