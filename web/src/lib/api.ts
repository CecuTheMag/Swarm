import type { ApiError } from '#lib/protocol/ApiError.ts';
import { sayRefusal } from './api-text.ts';

/** A failed API call: the HTTP status (0 when nothing answered) and the coordinator's message. */
export class ApiFailure extends Error {
	constructor(
		readonly status: number,
		message: string
	) {
		super(message);
	}
}

/**
 * Calls the coordinator's REST API on this site's origin with the session cookie.
 * Returns the parsed body (or undefined for 204), throws `ApiFailure` otherwise.
 */
export async function api<T = unknown>(
	path: string,
	init: { method?: string; body?: unknown } = {}
): Promise<T> {
	let res: Response;
	try {
		res = await fetch(path, {
			method: init.method ?? (init.body === undefined ? 'GET' : 'POST'),
			credentials: 'same-origin',
			headers: init.body === undefined ? {} : { 'content-type': 'application/json' },
			body: init.body === undefined ? undefined : JSON.stringify(init.body)
		});
	} catch (e) {
		throw new ApiFailure(0, e instanceof Error ? e.message : String(e));
	}
	if (res.status === 204) return undefined as T;
	const text = await res.text();
	if (!res.ok) throw new ApiFailure(res.status, refusalIn(text) ?? res.statusText);
	return (text ? JSON.parse(text) : undefined) as T;
}

/** The message in a refusal's body; a proxy in front of the coordinator answers in HTML. */
function refusalIn(text: string): string | undefined {
	try {
		return (JSON.parse(text) as ApiError).error;
	} catch {
		return undefined;
	}
}

/** Whether a call failed because there is no such thing (or it is not ours to see). */
export const isMissing = (e: unknown) => e instanceof ApiFailure && e.status === 404;

/** A failure said plainly: what happened and what to do about it. */
export function failureText(e: unknown): string {
	if (!(e instanceof ApiFailure)) return e instanceof Error ? e.message : String(e);
	switch (e.status) {
		case 0:
			return 'Няма връзка със сървъра. Проверете интернета и опитайте пак.';
		case 401:
			return 'Сесията изтече. Влезте отново.';
		case 403:
			return 'Нямате права за това действие.';
		case 404:
			return 'Не е намерено.';
		case 413:
			return 'Файлът е твърде голям.';
		case 429:
			return 'Твърде много опити. Опитайте след малко.';
	}
	const said = sayRefusal(e.message);
	if (said) return said;
	// The coordinator's own reasons for "not now" are in Bulgarian already (heal.rs).
	if (/[а-я]/i.test(e.message)) return e.message;
	return e.status >= 500
		? 'Сървърът не отговаря в момента. Опитайте след малко.'
		: `Сървърът не прие това: ${e.message}`;
}
