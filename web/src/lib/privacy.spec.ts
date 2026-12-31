import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import { unzip } from './files/zip.ts';
import { consentDocx, KEEP } from './privacy.ts';

const source = (path: string) => readFileSync(new URL(`../../../${path}`, import.meta.url), 'utf8');
const rust = (file: string) => source(`crates/coordinator/src/${file}.rs`);

function number(text: string, pattern: RegExp): number {
	const found = pattern.exec(text);
	expect(found, String(pattern)).not.toBeNull();
	return Number(found![1]);
}

test('every period on the page is the one the server keeps to', () => {
	const own = rust('own_account');
	expect(KEEP).toEqual({
		sessionDays: number(rust('auth'), /SESSION_DAYS: i64 = (\d+);/),
		idleDays: number(rust('auth'), /IDLE_DAYS: i32 = (\d+);/),
		knownDays: number(rust('auth'), /KNOWN_DAYS: i64 = (\d+);/),
		inviteDays: number(rust('networks/mod'), /INVITE_DAYS: i32 = (\d+);/),
		lapsedInviteDays: number(rust('privacy'), /LAPSED_INVITE_DAYS: i32 = (\d+);/),
		passwordLinkHours: number(own, /PASSWORD_LINK_HOURS: i32 = (\d+);/),
		requestDays: number(own, /REQUEST_DAYS: i32 = (\d+);/),
		journalDays: number(rust('journal'), /KEEP_DAYS: i32 = (\d+);/),
		copiesDays: number(rust('lib'), /KEEP_COPIES: [\w:]+ = [\w:]+from_secs\((\d+) \* 86_400\)/),
		incidentDays: number(rust('heal'), /KEEP_DAYS: i64 = (\d+);/),
		unusedSoundHours:
			number(rust('speech'), /UNUSED_FOR: Duration = Duration::from_secs\((\d+)\)/) / 3600,
		backupDays: number(source('deploy/compose.server.yaml'), /BACKUP_KEEP_DAYS: "(\d+)"/)
	});
});

test('the consent form is a Word file that says it is a draft and names the periods', async () => {
	const text = (await unzip(consentDocx(), () => true)).get('word/document.xml')!;
	for (const part of ['Образец', 'родител или настойник', `${KEEP.backupDays} дни`, '14 години'])
		expect(text).toContain(part);
});
