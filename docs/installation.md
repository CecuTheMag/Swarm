# Инсталиране и пускане

## За участник в мрежата (без инсталиране)

Отворете връзката на мрежата или сканирайте QR кода ѝ в модерен браузър и натиснете „Включи се“.
За графичния процесор е нужен браузър с WebGPU; без него устройството смята на процесора.

## Приложението за компютър

Отворете https://swarmrelay.duckdns.org/download: страницата предлага файла за вашата система и
казва стъпките. Всички издания са и в GitHub Releases; `SHA256SUMS` е до файловете.
Приложението „Рояк“: [desktop/README.md](../desktop/README.md). Само агентът, без прозорец:
[agent.md](agent.md). Инсталаторите не са подписани и системата предупреждава при първото пускане.

## Цялата система на своя машина

Нужни са Docker, Rust (версията е в `rust-toolchain.toml`), Node с pnpm и
[`just`](https://github.com/casey/just).

```bash
git clone https://github.com/CecuTheMag/Swarm.git
cd Swarm
docker compose up -d
(cd web && pnpm install)
just coordinator
```

В още два терминала:

```bash
just web
```

```bash
just sim 4
```

Сайтът е на http://localhost:7701, координаторът — на порт 7700. `just job` пуска пробна задача.
Администратор на платформата и мрежи: [ръководството](https://swarmrelay.duckdns.org/guide).

## Сървър

`just deploy user@server` изгражда и пуска всичко с Docker на сървъра; тайните остават в
`~/swarm.env` на сървъра. Първият администратор: `just admin-create имейл user@server`.
Адрес и HTTPS: [public-address.md](public-address.md). Резервни копия и възстановяване:
[restore.md](restore.md). Обновяване на агентите: [agent-updates.md](agent-updates.md).

## Проверка без ИИ

Проектът се пуска и проверява без никакъв асистент с ИИ и без графичен процесор:
`just sim` дава устройства, а тестовете са в [testing.md](testing.md).
