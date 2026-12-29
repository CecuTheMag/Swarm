// A computer room filling up (spec 0051): the installer's address, and what each computer
// needs, in words.
import { deviceTitle } from '#lib/device-name.ts';
import type { DeviceView } from '#lib/protocol/DeviceView.ts';

/** The site the released agents connect to by themselves (`PUBLIC_URL` in crates/agent). */
const BUILT_IN_HOST = 'swarmrelay.duckdns.org';

/** The installer's file name: the code in it says which network to join. */
export const installerName = (code: string) => `Royak-${code}.msi`;

/** What an installer needs to be told besides the code: nothing on the public site. */
export function installerOptions(host: string): string {
	return host === BUILT_IN_HOST ? '' : ` OPTIONS="--url wss://${host}/ws/worker"`;
}

/** Whether a double click is enough, or only the command connects to this site. */
export const nameIsEnough = (host: string) => host === BUILT_IN_HOST;

/** The silent installation for a script or a group policy. */
export function installCommand(code: string, host: string): string {
	return `msiexec /i "${installerName(code)}"${installerOptions(host)} /qn`;
}

export const removeCommand = (code: string) => `msiexec /x "${installerName(code)}" /qn`;

export type RoomState =
	'waiting' | 'blocked' | 'gone' | 'paused' | 'fresh' | 'old' | 'resting' | 'fine';

const agentVersion = (d: DeviceView) =>
	/^swarm-agent-(\d+)\.(\d+)\.(\d+)$/
		.exec(d.client_version ?? '')
		?.slice(1)
		.map(Number);

/** Whether `version` is older than `latest` ("0.1.2"). */
function older(version: number[], latest: string): boolean {
	const other = latest.split('.').map(Number);
	const at = version.findIndex((n, i) => n !== other[i]);
	return at >= 0 && version[at] < other[at];
}

/** The computers with the agent: those a room is made of, without phones and browsers. */
export const roomComputers = (devices: DeviceView[]) =>
	devices.filter((d) => d.backend === 'native');

export function roomState(d: DeviceView, latest: string | null): RoomState {
	if (d.status === 'pending') return 'waiting';
	if (d.blocked) return 'blocked';
	if (!d.online && !d.resting) return 'gone';
	if (d.paused) return 'paused';
	const version = agentVersion(d);
	if (latest && version && older(version, latest)) return 'old';
	if (d.resting) return 'resting';
	return d.units_done === 0 ? 'fresh' : 'fine';
}

/** The state in a few words, and what to do about it; nothing to do is null. */
export function roomText(state: RoomState): { label: string; help: string | null } {
	switch (state) {
		case 'waiting':
			return { label: 'чака одобрение', help: 'Одобрете го и започва веднага.' };
		case 'blocked':
			return {
				label: 'блокиран',
				help: 'Давал е грешни отговори и вече не получава части. Работата му се смята наново от други.'
			};
		case 'gone':
			return {
				label: 'няма връзка',
				help: 'Изключен е или мрежата му не стига дотук. Ако работи, пуснете на него проверката от листа за администратора.'
			};
		case 'paused':
			return { label: 'на пауза', help: 'Пуснете го от „Компютри“.' };
		case 'old':
			return {
				label: 'стара версия',
				help: 'Инсталирайте новата върху нея. Настройките остават.'
			};
		case 'fresh':
			return {
				label: 'свързан, още не е изчислявал',
				help: 'Започва, когато има задача и никой не го ползва.'
			};
		case 'resting':
			return {
				label: 'изчаква',
				help: 'Някой го ползва или го е спрял за малко. Продължава сам.'
			};
		case 'fine':
			return { label: 'свързан, изчислява', help: null };
	}
}

const ORDER: RoomState[] = ['waiting', 'gone', 'old', 'paused', 'fresh', 'resting', 'fine'];

/** What needs somebody first, then by name, PC2 before PC10. */
export function inOrder(devices: DeviceView[], latest: string | null) {
	return roomComputers(devices)
		.map((device) => ({ device, state: roomState(device, latest) }))
		.sort(
			(a, b) =>
				ORDER.indexOf(a.state) - ORDER.indexOf(b.state) ||
				(deviceTitle(a.device) ?? '').localeCompare(deviceTitle(b.device) ?? '', 'bg', {
					numeric: true
				})
		);
}

/** A whole number of computers from what was typed, or null. */
export function expectedCount(text: string): number | null {
	const n = Number(text.trim());
	return Number.isInteger(n) && n >= 1 && n <= 2000 ? n : null;
}
