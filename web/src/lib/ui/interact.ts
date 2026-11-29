import type { Action } from 'svelte/action';

/** True where motion should stay still (reduced motion) or there is no fine pointer. */
const still = () =>
	typeof matchMedia === 'undefined' || matchMedia('(prefers-reduced-motion: reduce)').matches;
const finePointer = () =>
	typeof matchMedia !== 'undefined' && matchMedia('(hover: hover) and (pointer: fine)').matches;

/**
 * Sets --px/--py on the element to the pointer's position inside it, so a `.spot` card's
 * border and glow follow the pointer. One rAF per frame at most; nothing on touch screens.
 */
export const spotlight: Action<HTMLElement> = (node) => {
	if (!finePointer()) return;
	let frame = 0;
	let x = 0;
	let y = 0;
	const move = (e: PointerEvent) => {
		const r = node.getBoundingClientRect();
		x = e.clientX - r.left;
		y = e.clientY - r.top;
		if (frame) return;
		frame = requestAnimationFrame(() => {
			frame = 0;
			node.style.setProperty('--px', `${x}px`);
			node.style.setProperty('--py', `${y}px`);
		});
	};
	node.addEventListener('pointermove', move);
	return {
		destroy() {
			cancelAnimationFrame(frame);
			node.removeEventListener('pointermove', move);
		}
	};
};

/**
 * Spotlight for every `.spot` card under the node: one listener for a whole page section.
 */
export const spotlights: Action<HTMLElement> = (node) => {
	if (!finePointer()) return;
	let frame = 0;
	let last: PointerEvent | null = null;
	const move = (e: PointerEvent) => {
		last = e;
		if (frame) return;
		frame = requestAnimationFrame(() => {
			frame = 0;
			if (!last) return;
			for (const card of node.querySelectorAll<HTMLElement>('.spot, .spot-border, .spot-glow')) {
				const r = card.getBoundingClientRect();
				card.style.setProperty('--px', `${last.clientX - r.left}px`);
				card.style.setProperty('--py', `${last.clientY - r.top}px`);
			}
		});
	};
	node.addEventListener('pointermove', move);
	return {
		destroy() {
			cancelAnimationFrame(frame);
			node.removeEventListener('pointermove', move);
		}
	};
};

/**
 * Pulls the element a little towards the pointer while it hovers, and lets it spring back.
 * `strength` is the share of the pointer's offset the element follows.
 */
export const magnetic: Action<HTMLElement, number | undefined> = (node, strength = 0.22) => {
	if (!finePointer() || still()) return;
	let frame = 0;
	const move = (e: PointerEvent) => {
		const r = node.getBoundingClientRect();
		const dx = (e.clientX - (r.left + r.width / 2)) * strength;
		const dy = (e.clientY - (r.top + r.height / 2)) * strength;
		cancelAnimationFrame(frame);
		frame = requestAnimationFrame(() => {
			node.style.translate = `${dx.toFixed(1)}px ${dy.toFixed(1)}px`;
		});
	};
	const leave = () => {
		cancelAnimationFrame(frame);
		node.style.translate = '';
	};
	node.style.transition = `${node.style.transition ? node.style.transition + ', ' : ''}translate 420ms cubic-bezier(0.22, 1, 0.36, 1)`;
	node.addEventListener('pointermove', move);
	node.addEventListener('pointerleave', leave);
	return {
		destroy() {
			cancelAnimationFrame(frame);
			node.removeEventListener('pointermove', move);
			node.removeEventListener('pointerleave', leave);
		}
	};
};

/**
 * Tilts a card in 3D towards the pointer, a few degrees at most.
 */
export const tilt: Action<HTMLElement, number | undefined> = (node, degrees = 5) => {
	if (!finePointer() || still()) return;
	let frame = 0;
	const move = (e: PointerEvent) => {
		const r = node.getBoundingClientRect();
		const nx = (e.clientX - r.left) / r.width - 0.5;
		const ny = (e.clientY - r.top) / r.height - 0.5;
		cancelAnimationFrame(frame);
		frame = requestAnimationFrame(() => {
			node.style.transform = `perspective(900px) rotateX(${(-ny * degrees).toFixed(2)}deg) rotateY(${(nx * degrees).toFixed(2)}deg)`;
		});
	};
	const leave = () => {
		cancelAnimationFrame(frame);
		node.style.transform = '';
	};
	node.style.transition = 'transform 600ms cubic-bezier(0.22, 1, 0.36, 1)';
	node.style.willChange = 'transform';
	node.addEventListener('pointermove', move);
	node.addEventListener('pointerleave', leave);
	return {
		destroy() {
			cancelAnimationFrame(frame);
			node.removeEventListener('pointermove', move);
			node.removeEventListener('pointerleave', leave);
		}
	};
};

/**
 * Adds `.inview` while the element is on screen, for animations that should run only
 * where someone can see them (and stop costing anything once scrolled past). `once` keeps
 * the class after the first time; `onenter`/`onleave` are called as it comes and goes.
 */
export const inview: Action<
	HTMLElement,
	{ once?: boolean; margin?: string; onenter?: () => void; onleave?: () => void } | undefined
> = (node, opts = {}) => {
	if (typeof IntersectionObserver === 'undefined') {
		node.classList.add('inview');
		opts.onenter?.();
		return;
	}
	const io = new IntersectionObserver(
		([entry]) => {
			if (entry.isIntersecting) {
				node.classList.add('inview');
				opts.onenter?.();
				if (opts.once) io.disconnect();
			} else if (!opts.once) {
				node.classList.remove('inview');
				opts.onleave?.();
			}
		},
		{ rootMargin: opts.margin ?? '0px 0px -10% 0px' }
	);
	io.observe(node);
	return { destroy: () => io.disconnect() };
};

/** Eases a number from `from` to `to` over `ms`, calling `step` each frame. Returns a stop. */
export function tween(from: number, to: number, ms: number, step: (v: number) => void): () => void {
	if (still() || from === to) {
		step(to);
		return () => {};
	}
	const start = performance.now();
	let frame = requestAnimationFrame(function tick(t) {
		const k = Math.min(1, (t - start) / ms);
		const e = 1 - (1 - k) ** 4;
		step(from + (to - from) * e);
		if (k < 1) frame = requestAnimationFrame(tick);
	});
	return () => cancelAnimationFrame(frame);
}

/** A short tap on the phone's vibration motor, where there is one. */
export function haptic(pattern: number | number[] = 8) {
	try {
		if (typeof navigator !== 'undefined' && 'vibrate' in navigator && !still()) {
			navigator.vibrate(pattern);
		}
	} catch {
		// Not every browser lets a page vibrate; nothing depends on it.
	}
}

/**
 * For a row that scrolls sideways: `data-fade` on the node says which edges have more to
 * scroll to (`start`, `end`, `both`), so CSS can fade them instead of cutting a word.
 */
export const edgeFade: Action<HTMLElement> = (node) => {
	const sync = () => {
		const start = node.scrollLeft > 2;
		const end = node.scrollLeft + node.clientWidth < node.scrollWidth - 2;
		const fade = start && end ? 'both' : start ? 'start' : end ? 'end' : '';
		if (fade) node.dataset.fade = fade;
		else delete node.dataset.fade;
	};
	const ro = new ResizeObserver(sync);
	ro.observe(node);
	for (const child of node.children) ro.observe(child);
	node.addEventListener('scroll', sync, { passive: true });
	sync();
	return {
		destroy() {
			ro.disconnect();
			node.removeEventListener('scroll', sync);
		}
	};
};
