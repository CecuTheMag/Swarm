// What the privacy page promises (spec 0055), and the draft of a consent form for lessons.

import { writeDocx } from './files/docx.ts';

/** How long things are kept. privacy.spec.ts compares each with the server's own code. */
export const KEEP = {
	sessionDays: 30,
	idleDays: 14,
	knownDays: 180,
	inviteDays: 14,
	lapsedInviteDays: 30,
	passwordLinkHours: 48,
	requestDays: 30,
	journalDays: 365,
	copiesDays: 7,
	incidentDays: 30,
	unusedSoundHours: 1,
	backupDays: 14
} as const;

/** Said by whoever sends a recording, before any of it leaves the browser. */
export const NOT_ASKED = 'Отбележете, че хората в записа са съгласни. Без това не го изпращаме.';

const BLANK = '…………………………………………';

/** A form for recording lessons: a draft, for the school to change and approve. */
export function consentDocx(): Uint8Array<ArrayBuffer> {
	return writeDocx([
		{ text: 'Съгласие за запис на уроци', style: 'Title' },
		{
			text: 'Образец. Училището го преглежда, променя и одобрява, преди да го раздаде.',
			style: 'Note'
		},
		{ text: `Училище: ${BLANK}` },
		{ text: `Учител, който записва: ${BLANK}` },
		{ text: `Уроци (предмет, клас): ${BLANK}` },
		{ text: `Записва се от ${BLANK} до ${BLANK}` },
		{
			text: `Аз, ${BLANK}, родител или настойник на ${BLANK} от ${BLANK} клас, съм съгласен/съгласна гласът на детето ми да бъде записван в тези уроци.`
		},
		{
			lead: 'За какво.',
			text: `Компютър превръща записа в текст. Текстът се използва само за: ${BLANK}`
		},
		{
			lead: 'Къде.',
			text: 'Записът отива по криптирана връзка до сървъра на Рояк и до компютрите в мрежата на училището, които правят текста. Не се дава на други хора и услуги и с него не се обучава изкуствен интелект.'
		},
		{
			lead: 'Колко време.',
			text: `Звукът се изтрива от сървъра до минута, след като текстът е готов. В криптираните резервни копия на сървъра може да остане най-много ${KEEP.backupDays} дни. Текстът се изтрива най-късно на ${BLANK}`
		},
		{
			lead: 'Доброволно е.',
			text: 'Мога да откажа или да оттегля съгласието си по всяко време, като кажа на учителя. За детето няма последици, а записите и текстовете с неговия глас се изтриват.'
		},
		{
			lead: 'Кой отговаря.',
			text: `Училището е администратор на личните данни. Длъжностно лице по защита на данните: ${BLANK}. Мога да поискам да видя, поправя или изтрия данните, и да подам жалба до Комисията за защита на личните данни.`
		},
		{ text: `Дата: ${BLANK}` },
		{ text: `Подпис на родителя: ${BLANK}` },
		{ text: `Подпис на ученика, ако е навършил 14 години: ${BLANK}` }
	]);
}
