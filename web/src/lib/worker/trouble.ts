// Why this device does not help right now, said to the person holding it. The coordinator
// speaks English, for programs (ws.rs); trouble.spec.ts reads its refusals.

const SAID: [RegExp, string][] = [
	[
		/^this device is blocked/,
		'Това устройство е блокирано, защото върна твърде много грешни резултати. Кажете на човека, който управлява мрежата.'
	],
	[
		/^this device was removed/,
		'Това устройство беше премахнато от мрежата. Ако е станало по погрешка, кажете на човека, който я управлява.'
	],
	[
		/^this network does not exist/,
		'Няма такава мрежа: връзката може да е стара. Поискайте нова от човека, който ви я даде.'
	],
	[
		/^GPU device lost/,
		'Графичният процесор спря да отговаря. Презаредете страницата и натиснете „Включи се“.'
	],
	[
		/\bkey\b/,
		'Браузърът не успя да докаже, че това е същото устройство. Презаредете страницата и натиснете „Включи се“.'
	],
	[
		/protocol|version|malformed|unknown variant/,
		'Страницата е от по-стара версия. Презаредете я и натиснете „Включи се“.'
	]
];

const OTHER = 'Нещо се обърка. Ако не се оправи до минута, презаредете страницата.';

export function sayTrouble(message: string): string {
	return SAID.find(([pattern]) => pattern.test(message))?.[1] ?? OTHER;
}
