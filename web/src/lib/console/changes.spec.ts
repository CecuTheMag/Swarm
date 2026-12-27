import { describe, expect, it } from 'vitest';
import type { JournalEntry } from '#lib/protocol/JournalEntry.ts';
import { did, who } from './changes';

const entry = (more: Partial<JournalEntry>): JournalEntry => ({
	id: 1,
	at: 0,
	who: 'Ана',
	key: null,
	action: 'network_made',
	person: null,
	thing: null,
	detail: null,
	...more
});

describe('who changed what, in words', () => {
	it('names a person, a key, or nobody', () => {
		expect(who(entry({}))).toBe('Ана');
		expect(who(entry({ who: null, key: 'Сайт' }))).toBe('Програма с ключ „Сайт“');
		expect(who(entry({ who: null }))).toBe('Изтрит профил');
	});

	it('says what was done and to whom', () => {
		expect(did(entry({ action: 'rules_changed', detail: 'name,hours' }))).toBe(
			'промени правилата: името, работното време'
		);
		expect(did(entry({ action: 'role_changed', person: 'Борис', detail: 'owner' }))).toBe(
			'смени ролята на Борис: собственик'
		);
		expect(did(entry({ action: 'member_removed' }))).toBe('премахна изтрит профил от мрежата');
		expect(did(entry({ action: 'job_deleted', detail: 'tt' }))).toBe('изтри задача „Разписание“');
		expect(did(entry({ action: 'device_removed', thing: '' }))).toBe('премахна компютър без име');
	});

	it('tells an invitation to a network from one to the site', () => {
		expect(did(entry({ action: 'invited', detail: 'viewer' }))).toBe(
			'направи покана за наблюдател'
		);
		expect(did(entry({ action: 'invited' }))).toBe('направи покана за нов профил');
	});
});
