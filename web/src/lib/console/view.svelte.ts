// The console's simple and full view (spec 0043): what a person starts with, and
// everything there is. Kept in this browser; private windows without storage stay simple.
const KEY = 'swarm.console.full';

class ConsoleView {
	full = $state(false);

	constructor() {
		try {
			this.full = localStorage.getItem(KEY) === '1';
		} catch {
			// Not kept: simple.
		}
	}

	set(full: boolean) {
		this.full = full;
		try {
			localStorage.setItem(KEY, full ? '1' : '0');
		} catch {
			// Lasts until the page is closed.
		}
	}
}

export const consoleView = new ConsoleView();
