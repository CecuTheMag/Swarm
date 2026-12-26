import type { Action } from 'svelte/action';

/**
 * A block that scrolls sideways when it does not fit. While it does, it can be reached with
 * the Tab key and moved with the arrows (WCAG 2.1.1); when everything fits, there is nothing
 * to stop at.
 */
export const rail: Action<HTMLElement> = (node) => {
	const update = () => {
		if (node.scrollWidth > node.clientWidth + 1) node.tabIndex = 0;
		else node.removeAttribute('tabindex');
	};
	const observer = new ResizeObserver(update);
	observer.observe(node);
	for (const child of node.children) observer.observe(child);
	return { destroy: () => observer.disconnect() };
};
