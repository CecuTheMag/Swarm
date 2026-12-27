// The site is built once per language (spec 0049): Bulgarian in build/, English in
// build-en/. A visitor's cookie says which one answers; without it, the Bulgarian one.
// Each build keeps its scripts under its own folder, so a page that is already open goes
// on working after the language is changed in another tab.

/** @param {import('node:http').IncomingMessage} req */
export const wantsEnglish = (req) =>
	req.url?.startsWith('/_en/') ||
	(!req.url?.startsWith('/_app/') &&
		/(?:^|;\s*)swarm-lang=en(?:;|$)/.test(req.headers.cookie ?? ''));
