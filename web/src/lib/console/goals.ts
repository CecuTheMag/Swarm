// Ready goals for a team of coding computers (spec 0066): one press starts one. The tests are
// what the finished module must pass; a test runs each against a right answer and an empty one.

export interface Goal {
	id: string;
	name: string;
	/** What it shows, for a person choosing. */
	text: string;
	goal: string;
	tests: string;
}

export const GOALS: Goal[] = [
	{
		id: 'grades',
		name: 'Успехът на един клас',
		text: 'Средни оценки, най-добрите ученици и класиране.',
		goal: `Модул за оценките на един клас. marks е речник: име на ученик → списък с оценките му.
average(grades): средното на списъка, закръглено до 2 знака; за празен списък 0.
ranking(marks): списък от двойки (име, средно), най-високото първо; при равни средни по азбучен ред на имената.
best(marks): списък с имената на всички ученици с най-високото средно, по азбучен ред; за празен речник празен списък.`,
		tests: `MARKS = {'Boris': [5, 6], 'Ana': [6, 5], 'Vera': [4, 4, 5], 'Georgi': []}

def test_average():
    assert average([4, 4, 5]) == 4.33
    assert average([6]) == 6
    assert average([]) == 0

def test_ranking():
    assert [tuple(r) for r in ranking(MARKS)] == [('Ana', 5.5), ('Boris', 5.5), ('Vera', 4.33), ('Georgi', 0)]

def test_best():
    assert best(MARKS) == ['Ana', 'Boris']
    assert best({}) == []
`
	},
	{
		id: 'cipher',
		name: 'Таен шифър и разбиването му',
		text: 'Шифърът на Цезар: скриване, четене и отгатване на ключа.',
		goal: `Модул за шифъра на Цезар с латинските букви.
encode(text, key): всяка буква се мести с key места напред в азбуката, след z идва a; главните остават главни, другите знаци не се променят.
decode(text, key): обратното на encode.
counts(text): речник от всяка срещната буква, като малка, към броя ѝ; другите знаци не се броят.
guess(text): ключът от 0 до 25, с който е шифрован английски текст, като най-честата буква в шифрования текст отговаря на e.`,
		tests: `TEXT = 'Every evening the bees sleep between the green trees.'

def test_encode():
    assert encode('Hello, xyz!', 3) == 'Khoor, abc!'
    assert encode('abc', 0) == 'abc'

def test_decode():
    assert decode('Khoor, abc!', 3) == 'Hello, xyz!'
    assert decode(encode(TEXT, 19), 19) == TEXT

def test_counts():
    assert counts('Abba, c!') == {'a': 2, 'b': 2, 'c': 1}

def test_guess():
    assert guess(encode(TEXT, 7)) == 7
    assert guess(TEXT) == 0
`
	},
	{
		id: 'calendar',
		name: 'Календар',
		text: 'Високосни години, дни в месеца, ден от седмицата.',
		goal: `Модул за календара, без да се използва модулът datetime.
is_leap(year): дали годината е високосна по григорианския календар.
days_in(year, month): броят дни на месеца от 1 до 12.
weekday(year, month, day): денят от седмицата, 1 за понеделник до 7 за неделя. По този календар 1 януари на година 1 е понеделник: бройте дните от него.
month_table(year, month): списък от седмици, всяка от 7 числа от понеделник до неделя; 0, където денят е от друг месец.`,
		tests: `def test_is_leap():
    assert [y for y in (1900, 2000, 2024, 2027) if is_leap(y)] == [2000, 2024]

def test_days_in():
    assert [days_in(2027, m) for m in range(1, 13)] == [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    assert days_in(2028, 2) == 29

def test_weekday():
    assert weekday(2027, 3, 3) == 3
    assert weekday(2000, 1, 1) == 6
    assert weekday(1878, 3, 3) == 7

def test_month_table():
    table = [list(week) for week in month_table(2027, 2)]
    assert table == [[1, 2, 3, 4, 5, 6, 7], [8, 9, 10, 11, 12, 13, 14], [15, 16, 17, 18, 19, 20, 21], [22, 23, 24, 25, 26, 27, 28]]
    assert list(month_table(2027, 5)[0]) == [0, 0, 0, 0, 0, 1, 2]
`
	}
];
