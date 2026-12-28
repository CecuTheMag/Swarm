import type { ModelLoading } from '#lib/ai/runner.ts';
import type { Backend } from '#lib/protocol/Backend.ts';
import type { TemplateRef } from '#lib/protocol/TemplateRef.ts';
import type { JsonValue } from '#lib/protocol/serde_json/JsonValue.ts';

export type ComputeRequest =
	// `backend: 'wasm'` forces the CPU; otherwise the GPU is used when there is one.
	| { kind: 'init'; id: number; backend?: Backend }
	| { kind: 'run'; id: number; template: TemplateRef; params: JsonValue }
	| { kind: 'abort' };

export type ComputeResponse =
	| { kind: 'reply'; id: number; ok: true; value: unknown }
	// `unfit`: the device computes the unit's model wrongly (spec 0017).
	| { kind: 'reply'; id: number; ok: false; error: string; unfit?: boolean }
	// The model of the unit in hand is not ready yet; null once it is.
	| { kind: 'loading'; state: ModelLoading | null }
	| { kind: 'device_lost'; reason: string };
