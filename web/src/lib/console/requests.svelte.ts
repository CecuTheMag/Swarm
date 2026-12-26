import { api } from '#lib/api.ts';
import type { AccessRequestView } from '#lib/protocol/AccessRequestView.ts';

/** Requests for access or a new password (spec 0044): the platform admin's list, and how
 * many wait, which the sidebar shows, since no mail announces them. */
class AccessRequests {
	list = $state<AccessRequestView[]>([]);
	waiting = $derived(this.list.filter((r) => r.answered_at === null).length);

	async reload() {
		this.list = await api<AccessRequestView[]>('/api/admin/access-requests');
	}
}

export const accessRequests = new AccessRequests();
