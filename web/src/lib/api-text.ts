// What the coordinator refuses, said to the person it happens to (spec 0047). The API
// speaks English, for programs; the site's people read this. api-text.spec.ts reads the
// coordinator's source and fails when a message is missing here.

type Say = string | ((...found: string[]) => string);

const plural = (n: string, one: string, many: string) => `${n} ${n === '1' ? one : many}`;

const SAID: [RegExp, Say][] = [
	// Accounts (specs 0010, 0044).
	[/^wrong email or password$/, 'Грешен имейл или парола.'],
	[/^wrong password$/, 'Паролата не е вярна.'],
	[
		/^wrong code$/,
		'Кодът не е верен или вече е използван. Изчакайте следващия в приложението и опитайте пак.'
	],
	[
		/^a code from the authenticator app is needed$/,
		'Нужен е и код от приложението на телефона ви.'
	],
	[
		/^administrators switch on the second step first$/,
		'Първо включете втората стъпка при влизане от „Моят профил“.'
	],
	[/^the second step is already on$/, 'Втората стъпка вече е включена. Презаредете страницата.'],
	[/^the second step is off$/, 'Втората стъпка е изключена. Презаредете страницата.'],
	[/^a valid email address$/, 'Проверете имейла: изглежда непълен.'],
	[
		/^a password that is harder to guess$/,
		'Тази парола се налучква лесно. Сложете три-четири случайни думи или по-дълго изречение.'
	],
	[/^a password of at least (\S+) characters$/, (n) => `Паролата трябва да е поне ${n} знака.`],
	[/^could not set the password$/, 'Паролата не можа да се запази. Опитайте пак.'],
	[/^a name of (?:1 to|at most) (\S+) characters$/, (n) => `Напишете име до ${n} знака.`],
	[/^a note of at most (\S+) characters$/, (n) => `Съобщението може да е до ${n} знака.`],
	[
		/^someone else changed this part of the transcript meanwhile$/,
		'Друг човек промени тази част, докато пишехте. Вижте неговия текст по-долу; ако запазите пак, остава вашият.'
	],
	[/^the job is not a transcript$|^the job's recording cannot be read/, 'Тази задача не е препис.'],
	[
		/^piece (\S+) is not in the recording, or is there twice$/,
		'Тази част я няма в записа. Презаредете страницата.'
	],
	[/^names and terms are plain words$/, 'Напишете имената и термините само с думи и запетаи.'],
	[/^.+ of at most (\S+) characters$/, (n) => `Текстът може да е до ${n} знака.`],
	[
		/^an account with this email exists/,
		'Вече има профил с този имейл. Влезте и отворете връзката отново.'
	],
	[
		/^requests for access are switched off$/,
		'Искането на достъп е изключено. Обърнете се към човека, който ви е показал Рояк.'
	],
	[/^.+ are switched off$/, 'Тази възможност е изключена от администратора на платформата.'],
	[
		/^the only platform admin$/,
		'Вие сте единственият администратор на платформата и профилът не може да се изтрие.'
	],
	[
		/^the only owner of: (.*)$/s,
		(names) =>
			`Вие сте единственият собственик на: ${names}. Направете друг човек собственик от „Хора“ или изтрийте мрежата от „Правила“.`
	],

	// Networks and their rules.
	[
		/^a network needs an owner$/,
		'Мрежата трябва да има собственик. Първо направете друг човек собственик.'
	],
	[/^the public network cannot be deleted$/, 'Общата мрежа не може да се изтрие.'],
	[/^the public network keeps its code$/, 'Връзката на общата мрежа не се сменя.'],
	[/^max_power is /, 'Мощността е 25, 50, 75 или 100 процента.'],
	[/^opening hours must /, 'Часовете са от 0 до 24, а началото е преди края.'],
	[
		/^parts are kept for (\S+) to (\S+) days/,
		(from, to) => `Частите се пазят от ${from} до ${to} дни или завинаги.`
	],

	// Starting a job.
	[
		/^a network may have at most (\S+) jobs on the public network/,
		(n) => `Мрежата вече има ${n} задачи в общата мрежа. Изчакайте някоя да свърши или я спрете.`
	],
	[/^quorum must be between 1 and (\S+)$/, (n) => `Проверяващите устройства са от 1 до ${n}.`],
	[/^unknown (?:template|model|program) /, 'Този вид задача вече го няма. Презаредете страницата.'],
	[
		/^speech is transcribed only in private networks/,
		'Записи се преписват само в частна мрежа: в общата гласовете биха стигнали до чужди устройства.'
	],
	[
		/^a piece of the recording was not uploaded/,
		'Част от записа липсва на сървъра. Изберете файла отново и опитайте пак.'
	],
	[
		/^(?:this is not a piece of sound$|a piece is 1 to )/,
		'Записът не се качи добре. Изберете файла отново.'
	],
	[
		/^invalid params: a job needs 1 to (\S+) prompts$/,
		(n) => `Задачата може да има от 1 до ${n} текста.`
	],
	[
		/^invalid params: .+ is longer than (\S+) bytes$/,
		(n) =>
			`Някой от текстовете е твърде дълъг: може до ${Math.floor(Number(n) / 2) || n} букви на кирилица.`
	],
	[/^invalid params: (.*)$/s, (why) => `Нещо в настройките на задачата не е наред (${why}).`],
	[
		/^only program, language-model and speech jobs have outputs/,
		'Тази задача няма файл за изтегляне.'
	],
	[
		/^the job belongs to the network that sent it$/,
		'Задачата е на мрежата, която я е пуснала. Само тя може да я махне.'
	],
	[
		/^the job is part of a team's work/,
		'Задачата е част от работа на екип, която още не е свършила. Първо спрете екипа.'
	],
	[/^the goal is 1 to /, 'Напишете целта с думи, по-кратко.'],
	[
		/^tests are test_ functions, at most /,
		'Тестовете са функции с име test_… и са твърде дълги или липсват.'
	],

	// Programs of others.
	[/^(\S+) is required$/, 'Попълнете всички полета.'],
	[/^(\S+) may be at most (\S+) characters$/, (_, n) => `Някое от полетата е над ${n} знака.`],
	[/^name may not contain control characters$/, 'В името има невидими знаци. Напишете го наново.'],
	[/^source_url must be an https/, 'Адресът на изходния код трябва да започва с https://.'],
	[/^module is not base64/, 'Файлът на програмата не се прочете. Изберете го отново.'],

	// Schools and timetables.
	[
		/^a school may take at most (\S+) MiB$/,
		(n) => `Училището е над ${n} MB. Проверете дали файлът е правилният.`
	],
	[
		/^a network may keep at most (\S+) schools$/,
		(n) =>
			`Мрежата вече пази ${plural(n, 'училище', 'училища')}. Изтрийте някое, което не ползвате.`
	],
	[
		/^the school changed since version \S+: it is at version [^,]+(?:, saved by (.*))?$/s,
		(who) => `Междувременно училището е променено${who ? ` от ${who}` : ' другаде'}.`
	],
	[
		/^(?:a new school has no version|say which version the edit started from)$/,
		'Презаредете страницата и опитайте пак.'
	],
	[/^the job is not a timetable search$/, 'Тази задача не е разписание.'],
	[
		/^the search has not found its timetable yet$/,
		'Разписанието още се търси. Изчакайте да е готово.'
	],
	[
		/^the job's school cannot be read/,
		'Данните на училището в тази задача не се четат. Пуснете ново търсене.'
	],
	[
		/^hour .+ (?:is pinned|does not exist)/,
		'Закрепените часове не отговарят на училището. Презаредете страницата.'
	],
	[/^classes must be between 1 and (\S+)$/, (n) => `Паралелките са от 1 до ${n}.`],

	// The projector's experiments.
	[/^count must be between 1 and 3$/, 'Наведнъж се добавят от 1 до 3 измамника.'],
	[/^at most (\S+) cheaters at once$/, (n) => `Може до ${n} измамника едновременно.`],
	[/^this coordinator cannot add cheaters$/, 'На този сървър не могат да се добавят измамници.'],

	[
		/^text must not contain the NUL character$/,
		'В текста има невидим знак, който не може да се запише. Изтрийте го или го напишете наново.'
	],
	// Why a day's summary of the computers' health could not be written (heal.rs): the
	// server says these to people already.
	[/^През последното денонощие/, 'През последното денонощие устройствата не са открили проблеми.'],
	[
		/^В момента нито едно устройство/,
		'В момента нито едно устройство в мрежата няма езиков модел.'
	],
	[/^Задачите с езикови модели са изключени/, 'Задачите с езикови модели са изключени.'],
	[/^Моделът не отговори навреме/, 'Моделът не отговори навреме. Опитайте отново.'],
	[
		/^Моделът не можа да напише обобщение \((.*)\)/,
		(why) => `Моделът не можа да напише обобщение (${why}).`
	],

	[
		/^texts for the larger model stay in a private network$/,
		'Големият модел чете текстове само в собствена мрежа, не в публичната.'
	],
	[/^internal error$/, 'Нещо се обърка на сървъра. Опитайте след малко.']
];

/** The refusal in the site's language, or null for one that is not known here. */
export function sayRefusal(message: string): string | null {
	for (const [pattern, say] of SAID) {
		const found = message.match(pattern);
		if (found) return typeof say === 'string' ? say : say(...found.slice(1));
	}
	return null;
}
