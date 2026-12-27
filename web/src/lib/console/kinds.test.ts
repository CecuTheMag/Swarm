import { describe, expect, it } from 'vitest';
import { kindIcon, kindName } from './kinds';

describe('job kinds', () => {
	it('names every kind, and a program by its name', () => {
		expect(kindName({ template: 'chat', params: {} })).toBe('Разговор с модел');
		expect(kindName({ template: 'pytest', params: {} })).toBe('Тестове на Python');
		expect(kindName({ template: 'program', params: { name: 'Прости числа' } })).toBe(
			'Прости числа'
		);
		expect(kindName({ template: 'program', params: {} })).toBe('Програма');
		expect(kindName({ template: 'program', params: { name: 'Swarm experiments' } })).toBe(
			'Опит с много настройки'
		);
		expect(kindName({ template: 'something-new', params: {} })).toBe('something-new');
	});

	it('gives an unknown kind a neutral icon', () => {
		expect(kindIcon('pt')).toBe('image');
		expect(kindIcon('chat')).toBe('chip');
		expect(kindIcon('something-new')).toBe('atom');
	});
});
