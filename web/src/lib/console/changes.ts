// Lines of a journal in words (spec 0053): "Ана изтри училището „…“".
import { kindName } from '#lib/console/kinds.ts';
import type { JournalEntry } from '#lib/protocol/JournalEntry.ts';

const RULES: Record<string, string> = {
	name: 'името',
	join_mode: 'кой може да се включи',
	max_power: 'колко мощност се ползва',
	hours: 'работното време',
	paused: 'паузата',
	lend_idle: 'помощта за общата мрежа',
	keep_units_days: 'колко се пазят старите задачи',
	join_code: 'връзката за включване'
};

const ROLES: Record<string, string> = {
	owner: 'собственик',
	admin: 'администратор',
	viewer: 'наблюдател'
};

/** Whoever did it: a person, a program with a key, or someone whose account is deleted. */
export function who(e: JournalEntry): string {
	if (e.key !== null) return `Програма с ключ „${e.key}“`;
	return e.who ?? 'Изтрит профил';
}

/** What they did, to follow their name. */
export function did(e: JournalEntry): string {
	const person = e.person ?? 'изтрит профил';
	const thing = e.thing ?? '';
	const role = ROLES[e.detail ?? ''] ?? '';
	const kind = kindName({ template: e.detail ?? '', params: {} });
	switch (e.action) {
		case 'network_made':
			return 'създаде мрежата';
		case 'network_deleted':
			return `изтри мрежата „${thing}“`;
		case 'rules_changed': {
			const rules = (e.detail ?? '').split(',').map((r) => RULES[r] ?? r);
			return `промени правилата: ${rules.join(', ')}`;
		}
		case 'invited':
			return role ? `направи покана за ${role}` : 'направи покана за нов профил';
		case 'member_joined':
			return `прие покана и вече е ${role}`;
		case 'role_changed':
			return `смени ролята на ${person}: ${role}`;
		case 'member_removed':
			return `премахна ${person} от мрежата`;
		case 'member_left':
			return 'напусна мрежата';
		case 'key_made':
			return `създаде API ключ „${thing}“`;
		case 'key_revoked':
			return `спря API ключа „${thing}“`;
		case 'device_approved':
			return thing ? `прие компютъра „${thing}“` : 'прие компютър без име';
		case 'device_removed':
			return thing ? `премахна компютъра „${thing}“` : 'премахна компютър без име';
		case 'job_stopped':
			return `спря задача „${kind}“`;
		case 'job_accepted':
			return `прие без втора проверка резултатите на задача „${kind}“`;
		case 'job_deleted':
			return `изтри задача „${kind}“`;
		case 'school_made':
			return `добави училището „${thing}“`;
		case 'school_changed':
			return `промени училището „${thing}“`;
		case 'school_deleted':
			return `изтри училището „${thing}“`;
		case 'program_added':
			return `качи програмата „${thing}“`;
		case 'program_offered':
			return `предложи програмата „${thing}“ за общата мрежа`;
		case 'program_decided':
			return e.detail === 'approved'
				? `одобри програмата „${thing}“`
				: `отказа програмата „${thing}“`;
		case 'password_link_made':
			return `направи връзка за нова парола на ${person}`;
		case 'second_step_removed':
			return `изключи втората стъпка при влизане на ${person}`;
		case 'request_dismissed':
			return 'отхвърли молба за достъп';
		case 'feature_switched':
			return e.detail === 'on' ? `включи функцията „${thing}“` : `изключи функцията „${thing}“`;
	}
}
