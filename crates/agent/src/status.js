// The agent's status page: reads /status every two seconds; pause and resume send the
// header that only this page sends (see status.rs).
const $ = (id) => document.getElementById(id);

function describe(s) {
	if (s.paused_here) return ['hold', 'На пауза от този компютър'];
	const h = s.hold;
	if (h && h.reason === 'user_active')
		return ['hold', `Изчаква: компютърът се ползва (започва след ${Math.round(h.needed_s / 60)} мин без работа)`];
	if (h && h.reason === 'low_battery')
		return ['hold', `Изчаква: батерията е ${Math.round(h.charge * 100)} %`];
	if (h && h.reason === 'screen_in_use')
		return ['hold', 'Изчаква: програма държи екрана (филм, игра, презентация, разговор)'];
	if (h && h.reason === 'metered')
		return ['hold', 'Изчаква: връзката е с ограничен трафик (мобилни данни, споделена от телефон)'];
	if (!s.connected) return ['', 'Свързва се…'];
	const c = s.control && s.control.state;
	if (c === 'paused_by_owner') return ['hold', 'Собственикът на мрежата е спрял устройството'];
	if (c === 'network_paused') return ['hold', 'Мрежата е на пауза'];
	if (c === 'outside_hours') return ['hold', 'Извън работното време на мрежата'];
	if (c === 'pending_approval') return ['hold', 'Чака одобрение от собственика на мрежата'];
	return ['on', s.computing > 0 ? 'Изчислява' : 'Включен, чака работа'];
}

const CHECKS = { gpu: 'Видеокартата', model: 'Езиковият модел', python: 'Средата за Python', disk: 'Дискът', connection: 'Връзката', update: 'Новата версия' };
const ACTIONS = { gpu_off: 'изчислява на процесора', model_restart: 'зарежда модела отново', model_less_memory: 'дава на модела по-малко памет', python_refetch: 'изтегля Python отново', free_space: 'освобождава място', reconnect: 'свързва се отново', roll_back: 'връща предишната версия', none: 'само обяснение' };

async function refreshHeal() {
	let list;
	try {
		list = await (await fetch('/heal')).json();
	} catch {
		return;
	}
	const ul = $('heal');
	ul.replaceChildren();
	if (list.length === 0) {
		const li = document.createElement('li');
		li.textContent = 'Не са открити проблеми.';
		ul.append(li);
		return;
	}
	for (const i of list.slice(0, 10)) {
		const li = document.createElement('li');
		const when = new Date(i.at).toLocaleString('bg-BG', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
		const what = document.createElement('div');
		what.textContent = `${when} · ${CHECKS[i.check] ?? i.check}: ${i.actions.map((a) => ACTIONS[a] ?? a).join(', ') || 'без действие'} · ${i.healed ? 'поправено' : 'не е поправено'}`;
		li.append(what);
		if (i.explanation) {
			const e = document.createElement('div');
			e.textContent = `${i.explanation} (обяснение на модела)`;
			li.append(e);
		}
		const d = document.createElement('div');
		d.className = 'detail';
		d.textContent = i.symptom;
		li.append(d);
		ul.append(li);
	}
}

async function refresh() {
	refreshHeal();
	let s;
	try {
		s = await (await fetch('/status')).json();
	} catch {
		$('state').textContent = 'Агентът не отговаря';
		$('dot').className = 'dot';
		return;
	}
	const [kind, text] = describe(s);
	$('dot').className = 'dot ' + kind;
	$('state').textContent = text;
	$('called').textContent = s.name ?? (s.number ? `Компютър ${s.number}` : 'без номер');
	$('network').textContent = s.setup.network ? `код ${s.setup.network}` : 'Общата мрежа';
	$('completed').textContent = s.completed;
	$('accepted').textContent = s.accepted;
	$('computing').textContent = s.computing;
	const cap = s.network_power && s.network_power < s.power ? ` (мрежата: ${s.network_power} %)` : '';
	$('power').textContent = `${s.power} %${cap}`;
	for (const b of document.querySelectorAll('[data-power]'))
		b.classList.toggle('on', Number(b.dataset.power) === s.power);
	$('when').textContent = s.setup.when;
	$('threads').textContent = s.setup.threads;
	$('gpu').textContent = s.setup.gpu
		? `${s.setup.gpu}: ${s.setup.gpu_templates.join(', ')}`
		: 'няма, изчислява с процесора';
	$('telemetry').textContent = s.setup.telemetry
		? 'изпращат се на мрежата: по колко минути на час компютърът е бил свободен'
		: 'не се изпращат';
	$('version').textContent = s.update
		? `${s.setup.version} (излязла е ${s.update}: обновете пакета)`
		: s.setup.version;
	const b = $('toggle');
	b.hidden = false;
	b.textContent = s.paused_here ? 'Продължи' : 'Пауза';
	b.className = s.paused_here ? '' : 'secondary';
	b.dataset.action = s.paused_here ? 'resume' : 'pause';
}

$('toggle').addEventListener('click', async (e) => {
	await fetch('/' + e.currentTarget.dataset.action, {
		method: 'POST',
		headers: { 'x-swarm-agent': '1' }
	});
	refresh();
});

for (const b of document.querySelectorAll('[data-power]')) {
	b.addEventListener('click', async () => {
		await fetch('/power', {
			method: 'POST',
			headers: { 'x-swarm-agent': '1', 'content-type': 'application/json' },
			body: JSON.stringify({ power: Number(b.dataset.power) })
		});
		refresh();
	});
}

refresh();
setInterval(refresh, 2000);
