import type { NetworkView } from '#lib/protocol/NetworkView.ts';

/** What a job carries about its verification: only a choice the owner made, never the
 * public network's. Empty is the server's own rule. */
export const chosenCheck = (view: Pick<NetworkView, 'public'> | null, check: string) =>
	view?.public || !check ? {} : { quorum: Number(check) };
