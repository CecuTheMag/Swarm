// The signed-in account, its networks and the one chosen (spec 0031).

import type { NetworkView } from '$web/lib/protocol/NetworkView';
import { api, reason, type Session } from './api';

const CHOSEN = 'swarm-network';
export const PUBLIC_SERVER = 'https://swarmrelay.duckdns.org';

class Account {
	session = $state<Session | null>(null);
	/** Null until asked; then the session, or none. */
	checked = $state(false);
	networks = $state<NetworkView[]>([]);
	chosenId = $state<string | null>(localStorage.getItem(CHOSEN));
	error = $state<string | null>(null);

	chosen = $derived(
		this.networks.find((n) => n.id === this.chosenId) ??
			this.networks.find((n) => !n.public) ??
			this.networks[0] ??
			null
	);
	/** Admins and owners start and stop jobs and chat; viewers watch. */
	canAct = $derived(this.chosen?.role === 'admin' || this.chosen?.role === 'owner');

	async load() {
		try {
			this.session = await api.session();
			if (this.session) await this.loadNetworks();
		} catch (e) {
			this.error = reason(e);
		} finally {
			this.checked = true;
		}
	}

	async loadNetworks() {
		this.networks = await api.get<NetworkView[]>('/api/networks');
	}

	choose(id: string) {
		this.chosenId = id;
		localStorage.setItem(CHOSEN, id);
	}

	/** Set when the password was right and a code from the phone is needed too. */
	needsCode = $state(false);

	async signIn(server: string, email: string, password: string, code?: string) {
		this.error = null;
		try {
			this.session = await api.signIn(server, email, password, code);
			this.needsCode = false;
			await this.loadNetworks();
			return true;
		} catch (e) {
			const r = reason(e);
			if (r.startsWith('428')) {
				this.needsCode = true;
				return false;
			}
			this.error = r.startsWith('400')
				? code
					? 'Кодът не е верен или вече е използван. Изчакайте следващия.'
					: 'Грешен имейл или парола.'
				: r.startsWith('429')
					? 'Твърде много опити. Опитайте отново след малко.'
					: `Не стигаме до сървъра: ${r}`;
			return false;
		}
	}

	async signOut() {
		await api.signOut().catch(() => {});
		this.session = null;
		this.networks = [];
	}
}

export const account = new Account();
