// The site in English (spec 0049): what of a page is still in Bulgarian.

import { expect, type BrowserContext, type Page } from '@playwright/test';

const cookie = (page: Page) => ({
	name: 'swarm-lang',
	value: 'en',
	url: new URL(page.url()).origin
});

const inBulgarian = (page: Page) =>
	page.evaluate(async () => {
		const found: string[] = [];
		// What people called themselves and their networks stays as it is, and so does the
		// example school's name, which is part of its data. The public network's name is ours.
		type Named = { name: string; public?: boolean };
		const read = (path: string): Promise<Named[]> =>
			fetch(path).then((r) => (r.ok ? r.json() : []));
		const named = await Promise.all(
			['/api/networks', '/api/admin/accounts', '/api/admin/access-requests'].map(read)
		);
		const names = named
			.flat()
			.filter((n) => !n.public && n.name)
			.map((n) => n.name);
		const say = (what: string, text: string | null, at: Element | null) => {
			// Marked as Bulgarian: the switch back, and names that are nobody's to translate.
			// The list of changes quotes names that people gave: any other test's network too.
			const quoted = at?.closest('[data-testid="changes"]') ? /“[^”]*”/g : /$^/;
			const ours = names
				.reduce((t, name) => t.replaceAll(name, ''), text ?? '')
				.replace(quoted, '');
			if (
				/[а-я]/i.test(ours) &&
				!/^Примерна гимназия/.test(ours.trim()) &&
				!at?.closest('[lang="bg"]')
			) {
				found.push(`${what}: ${ours.trim().slice(0, 80)}`);
			}
		};
		say('title', document.title, null);
		say('html lang', document.documentElement.lang === 'en' ? null : 'не е en', null);
		const texts = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
		while (texts.nextNode()) {
			const at = texts.currentNode.parentElement;
			if (!at?.closest('script, style')) say('text', texts.currentNode.textContent, at);
		}
		for (const name of ['aria-label', 'title', 'placeholder', 'alt', 'aria-valuetext']) {
			for (const el of document.querySelectorAll(`[${name}]`)) say(name, el.getAttribute(name), el);
		}
		return [...new Set(found)];
	});

/** What the page at `path` says in Bulgarian to someone who chose English. */
export async function untranslated(page: Page, path: string): Promise<string[]> {
	const context: BrowserContext = page.context();
	await context.addCookies([cookie(page)]);
	try {
		await page.setViewportSize({ width: 390, height: 850 });
		await page.goto(path);
		await expect(page.locator('h1, h2').first()).toBeVisible();
		await page.waitForLoadState('networkidle', { timeout: 2_000 }).catch(() => {});
		const found = await inBulgarian(page);
		const wide = await page.evaluate(() => document.documentElement.scrollWidth);
		if (wide > 390) found.push(`the page scrolls sideways, it is ${wide} px wide`);
		return found.map((f) => `in English: ${f}`);
	} finally {
		await context.clearCookies({ name: 'swarm-lang' });
	}
}
