// A network's name for its join code, asked of the coordinator once per code.

import { api } from './api';

const names = $state<Record<string, string>>({});
const asked = new Set<string>();

/** The name to show for the agent's network: the public one, or a network's own name. */
export function networkName(url: string, code: string | null): string {
	if (!code) return 'Общата мрежа';
	if (!asked.has(code)) {
		asked.add(code);
		api
			.joinInfo(url, code)
			.then((i) => (names[code] = i.name))
			.catch(() => asked.delete(code));
	}
	return names[code] ?? `Мрежа ${code}`;
}
