import { describe, expect, it } from 'vitest';
import { modelName } from './model-name.ts';

describe('modelName', () => {
	it('leaves out how the file is packed, for an id and for a name', () => {
		expect(modelName('qwen4-35b-a3b-ud-iq2_xxs')).toBe('Qwen4 35B A3B');
		expect(modelName('Qwen4 35B A3B (UD-IQ2_XXS)')).toBe('Qwen4 35B A3B');
	});
	it('keeps what it does not know', () => {
		expect(modelName('onnx-community/whisper-large-v3-turbo')).toBe('Whisper large-v3 turbo');
		expect(modelName('someone/else')).toBe('someone/else');
	});
});
