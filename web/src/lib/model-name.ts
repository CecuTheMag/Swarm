import { aiCatalogText, asrCatalogText, codeCatalogText, imgCatalogText } from './templates.ts';

const NAMES = new Map(
	[aiCatalogText, asrCatalogText, codeCatalogText, imgCatalogText].flatMap((text) =>
		(JSON.parse(text) as { models: { id: string; name: string }[] }).models.map(
			(m) => [m.id, m.name] as const
		)
	)
);

/**
 * A model as people read it, by its catalog id or name: „Qwen4 35B A3B“, without how its
 * file is packed. The catalog itself keeps the full name: its hash is the template's.
 */
export const modelName = (model: string): string =>
	(NAMES.get(model) ?? model).replace(/ \(UD-[^)]*\)$/, '');
