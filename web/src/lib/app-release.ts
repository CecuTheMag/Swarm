// The desktop app's released installers (desktop/, spec 0030), as the download page offers
// them. The version is the released one: change it with the app's, after its release is out
// (app-release.spec.ts compares the two).

export const VERSION = '0.1.2';
const RELEASES = 'https://github.com/CecuTheMag/Swarm/releases';
const at = (file: string) => `${RELEASES}/download/desktop-v${VERSION}/${file}`;

export type System = 'windows' | 'mac' | 'linux';
export const ALL_FILES = `${RELEASES}/tag/desktop-v${VERSION}`;
export const SUMS = at('SHA256SUMS');

export const FILES = {
	windows: { url: at(`Rojak_${VERSION}_x64-setup.exe`), megabytes: 14 },
	mac: { url: at(`Rojak_${VERSION}_universal.dmg`), megabytes: 40 },
	deb: { url: at(`swarm-desktop_${VERSION}_amd64.deb`), megabytes: 23 },
	rpm: { url: at(`swarm-desktop-${VERSION}-1.x86_64.rpm`), megabytes: 23 },
	appimage: { url: at(`swarm-desktop_${VERSION}_amd64.AppImage`), megabytes: 99 }
};

/** The system to offer first; `null` on a phone or tablet, where there is no app. */
export function systemOf(userAgent: string, touchPoints = 0): System | null {
	if (/Android|iPhone|iPad|iPod/i.test(userAgent)) return null;
	// An iPad calls itself a Mac; no Mac has a touch screen.
	if (/Macintosh/i.test(userAgent)) return touchPoints > 1 ? null : 'mac';
	if (/Linux|X11/i.test(userAgent) && !/CrOS/i.test(userAgent)) return 'linux';
	return 'windows';
}

/** A network's join code from the page's address, or nothing. */
export const codeOf = (search: string) => {
	const code = new URLSearchParams(search).get('code') ?? '';
	return /^[a-z0-9]{4,32}$/i.test(code) ? code : null;
};
