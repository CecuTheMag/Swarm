// The site's language (spec 0049). It is built once per language; which build answers is
// decided by a cookie (languages.js), so changing it loads the page anew.

/** What this build speaks: the English one has 'en-GB' here (english.ts). */
export const LOCALE: string = 'bg-BG';
export const ENGLISH = LOCALE.startsWith('en');

/** The other language, named in itself. */
export const OTHER = ENGLISH
	? { lang: 'bg', short: 'БГ', name: 'Сайтът на български' }
	: { lang: 'en', short: 'EN', name: 'The site in English' };

/** A network's name as people see it: theirs, but the public one's is in the site's language. */
export const shownName = (name: string) => (/^Общата мрежа$/.test(name) ? 'Общата мрежа' : name);

export function switchLanguage() {
	const secure = location.protocol === 'https:' ? '; secure' : '';
	document.cookie = `swarm-lang=${OTHER.lang}; path=/; max-age=31536000; samesite=lax${secure}`;
	location.reload();
}
