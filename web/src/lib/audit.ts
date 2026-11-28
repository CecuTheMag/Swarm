import type { AuditSample } from '#lib/protocol/AuditSample.ts';
import type { JsonValue } from '#lib/protocol/serde_json/JsonValue.ts';

/** The templates whose accepted answers a device can recompute exactly (spec 0021). */
export const AUDITABLE = ['pi', 'nn'] as const;

/** Whether two JSON values are the same answer: same structure, same numbers, same text. */
export function sameAnswer(a: JsonValue, b: JsonValue): boolean {
	if (a === b) return true;
	if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
	if (Array.isArray(a) || Array.isArray(b)) {
		return (
			Array.isArray(a) &&
			Array.isArray(b) &&
			a.length === b.length &&
			a.every((v, i) => sameAnswer(v, b[i]))
		);
	}
	const keys = Object.keys(a);
	return (
		keys.length === Object.keys(b).length &&
		keys.every((k) => k in b && sameAnswer(a[k] as JsonValue, b[k] as JsonValue))
	);
}

/** Why a sample cannot be recomputed here, or null when it can. */
export function unsupported(sample: AuditSample): string | null {
	if (!(AUDITABLE as readonly string[]).includes(sample.template)) {
		return `Шаблонът „${sample.template}“ не се проверява побитово.`;
	}
	return null;
}
