/**
 * The page's theme: the system's (default), or one the visitor picked in the header.
 * app.html applies a stored choice before the first paint, so there is no flash; this keeps
 * <html data-theme>, the stored choice and the browser's theme colour in step afterwards.
 */

export type ThemeChoice = 'system' | 'light' | 'dark';
const KEY = 'swarm-theme';

function read(): ThemeChoice {
	try {
		const v = localStorage.getItem(KEY);
		return v === 'light' || v === 'dark' ? v : 'system';
	} catch {
		return 'system';
	}
}

class Theme {
	choice = $state<ThemeChoice>('system');
	/** What is on screen now: the choice, or the system's when there is none. */
	dark = $state(false);
	private media: MediaQueryList | null = null;

	init() {
		if (typeof window === 'undefined' || this.media) return;
		this.media = matchMedia('(prefers-color-scheme: dark)');
		this.choice = read();
		this.media.addEventListener('change', () => this.apply());
		this.apply();
	}

	set(choice: ThemeChoice) {
		this.choice = choice;
		try {
			if (choice === 'system') localStorage.removeItem(KEY);
			else localStorage.setItem(KEY, choice);
		} catch {
			// Private windows may refuse storage; the choice still holds for this page.
		}
		this.apply();
	}

	/** Light → dark → light, starting from what is on screen. */
	toggle() {
		this.set(this.dark ? 'light' : 'dark');
	}

	private apply() {
		const root = document.documentElement;
		if (this.choice === 'system') delete root.dataset.theme;
		else root.dataset.theme = this.choice;
		this.dark = this.choice === 'dark' || (this.choice === 'system' && !!this.media?.matches);
		for (const meta of document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"]')) {
			meta.content = this.dark ? '#0b0906' : '#f6f1e6';
		}
		window.dispatchEvent(new CustomEvent('swarm:theme'));
	}
}

export const theme = new Theme();

/**
 * Resolves a CSS colour (a token like `var(--brand)`, which may be a light-dark() pair) to
 * the rgb() the element would paint with, for drawing on a canvas.
 */
export function resolveColor(host: Element, css: string): string {
	const probe = document.createElement('span');
	probe.style.color = css;
	probe.style.display = 'none';
	host.appendChild(probe);
	const out = getComputedStyle(probe).color;
	probe.remove();
	return out;
}

/** `rgb(r g b)` / `rgb(r, g, b)` / `rgba(…)` at `alpha`. */
export function withAlpha(rgb: string, alpha: number): string {
	const n = rgb.match(/[\d.]+/g)?.map(Number) ?? [0, 0, 0];
	const a = (n.length > 3 ? n[3] : 1) * alpha;
	return `rgb(${n[0]} ${n[1]} ${n[2]} / ${a})`;
}
