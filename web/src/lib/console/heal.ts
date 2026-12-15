// Self-healing's words for people (spec 0034).
import type { Action } from '#lib/protocol/Action.ts';
import type { By } from '#lib/protocol/By.ts';
import type { Check } from '#lib/protocol/Check.ts';

const checks: Record<Check, string> = {
	gpu: 'графичната карта',
	model: 'езиковият модел',
	python: 'средата за Python',
	disk: 'дискът',
	connection: 'връзката',
	update: 'новата версия'
};

const actions: Record<Action, string> = {
	gpu_off: 'изчислява на процесора',
	model_restart: 'зарежда модела отново',
	model_less_memory: 'дава на модела по-малко памет',
	python_refetch: 'изтегля Python отново',
	free_space: 'освобождава място',
	reconnect: 'свързва се отново',
	roll_back: 'връща предишната версия',
	none: 'само обяснение'
};

const by: Record<By, string> = {
	rule: 'правило',
	local: 'собственият модел',
	peer: 'модел на друг компютър',
	nobody: '—'
};

export const checkLabel = (c: Check) => checks[c];
export const actionLabel = (a: Action) => actions[a];
export const byLabel = (b: By) => by[b];
