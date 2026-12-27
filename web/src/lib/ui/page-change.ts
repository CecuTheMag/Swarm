/** How long a page change waits for the browser to begin its cross-fade. */
const PATIENCE_MS = 400;

/**
 * Cross-fades to the next page. Resolves when the page may change: as the fade begins, or
 * after `patience` without it. A fade is decoration, and a browser too busy to draw one
 * must not keep people from the page they asked for.
 */
export function crossFade(
	start: (update: () => Promise<void>) => unknown,
	complete: Promise<void>,
	patience = PATIENCE_MS
): Promise<void> {
	return new Promise((change) => {
		const late = setTimeout(change, patience);
		start(async () => {
			clearTimeout(late);
			change();
			await complete;
		});
	});
}
