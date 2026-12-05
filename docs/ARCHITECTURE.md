# Архитектура vrox.vpn

Документ из двух частей. **Сначала — обзор текущего состояния** (что где
лежит и как работает сейчас). **Дальше — журнал решений** в
хронологическом порядке: почему сделано именно так, какие баги нашли и
как их диагностировали. Журнал не переписывается задним числом — ранние
разделы описывают план/состояние на момент написания и местами устарели
(это отмечено); актуальная картина — в обзоре.

## Обзор: текущее состояние

Один UI-кодбейс (Tauri 2: Rust + React 19) на Linux, Android и iOS/iPadOS. На
Mac (Apple Silicon) ставится та же iOS-сборка из TestFlight —
отдельной macOS-сборки нет (убрана, см. конец журнала). Старое
GTK4/libadwaita-приложение на Python и ветка `tauri-rewrite` — история,
всё живёт в `main`.

| | Linux | iOS / iPadOS / Mac (iOS-сборка) |
|---|---|---|
| Тоннель | sidecar `vroxcore` (форк hysteria2), TUN `tun-vroxory` | `NEPacketTunnelProvider` + Go `netunnel` (gomobile) |
| Управление из Rust | `engine/linux/` — `pkexec` + `privileged_helper.sh` | `engine/macos/` — `NETunnelProviderManager` через `objc2-network-extension` |
| Kill switch | nftables | `includeAllNetworks` |
| Маршрутизация Hysteria2 | выбранные домены и CIDR через `tun-vroxory` | тот же список через `includedRoutes` |
| Статистика/память | `/proc/net/dev`, RSS через helper | `sendProviderMessage` → `GetStats` из Go + `phys_footprint` |
| Экономия памяти | — | только на iPhone/iPad (`memoryConstrained`, на Mac выключена) |
| История трафика (30 дней) | пишет Rust (`traffic_history/recorder.rs`) | пишет расширение (`netunnel/history.go`) в App Group |
| Дистрибуция | `.deb` + самообновление (`version.json`) | TestFlight |

### Слои

1. **Go-ядро** (`packaging/hysteria2-patch/`). `build.sh` клонирует
   upstream `apernet/hysteria`, накладывает патчи маршрутизации и
   копирует наши файлы. Из этого дерева собираются:
   - `vroxcore` — CLI-клиент для Linux (linux-amd64/arm64), кладётся в
     `app/src-tauri/binaries/` (не коммитится);
   - `netunnel` — пакет для NE-расширения и Android VpnService: gVisor-стек, relay TCP/UDP через `hysteria/core/client`,
     лимиты relay-соединений, эвикшен при нехватке памяти (iOS),
     периодический и вызванный ошибками QUIC-реконнект. Биндится через
     `gomobile bind` в `ios/Frameworks/GoNetunnel.xcframework`
     (`ios/build-go-framework.sh`, ios-слайс).
2. **NE-расширение** (`ios/TunnelExtension/PacketTunnelProvider.swift`)
   — `excludeAPNs`/`excludeLocalNetworks`/… выставляет Rust на
   `NEVPNProtocol`, не расширение. Расширение определяет, запущено ли
   оно на Mac (`isiOSAppOnMac`), и передаёт Go `memoryConstrained`.
   Качает пакеты `packetFlow` ↔ Go, применяет маршруты, отвечает
   на `handleAppMessage` (трафик + разбивка памяти), на `wake()` форсит
   реконнект.
3. **Rust-бэкенд** (`app/src-tauri/src/`) — control-plane: подписки
   (`subscription.rs`), генерация конфига (`config_gen.rs`: YAML для
   Linux, JSON для NE и Android VpnService),
   настройки (`settings.rs`), пинг, трей (только
   desktop), самообновление (только Linux). `engine.rs` через `#[cfg]`
   ре-экспортирует `engine::linux` либо `engine::macos` (последний — для
   `any(target_os = "macos", target_os = "ios")`; macOS-таргет Rust
   оставлен только для `cargo check` на Mac, не поставляется). Все команды для
   фронтенда — в `commands.rs`.
4. **Фронтенд** (`app/src/`) — `App.tsx` собирает четыре экрана
   (`components/screens/`: Shield / Nodes / Stats / Settings) с нижним
   Dock (`ViewSwitcher.tsx`), логика в `hooks/`, дизайн по макету Claude
   Design (секция 03 — Dock), шрифты свои (`fonts.css`).

### Где что собирается

- **Linux**: `cd app && pnpm tauri build` → `.deb`.
- **iOS (iPhone, iPad, Mac)**: Tauri mobile, проект в `app/src-tauri/gen/apple/`
  (коммитится). Его `project.yml` добавляет таргет
  `VroxTunnelExtension` на тот же `PacketTunnelProvider.swift` +
  iOS-слайс фреймворка. `tauri.ios.conf.json` убирает `vroxcore`.
  Подробности и грабли — раздел «iOS: настоящее Tauri-приложение» в
  конце журнала.
  Сборка для TestFlight — `ios/build-testflight.sh`, загрузка — через
  Transporter.

### Известные открытые вопросы

- RU-bypass по доменам (directDomains) на NE не реализован — только
  geoip-диапазоны (см. «Фаза 3» в журнале).
- `ping.rs` спавнит системный `ping` — в песочнице iOS, скорее всего, не
  работает.
- `privileged_helper.sh` (Linux-only) попадает в iOS-бандл —
  Tauri копирует `bundle.resources` без фильтра по платформе.
- Исходящая очередь gVisor `channel.Endpoint` молча роняет пакеты при
  переполнении (см. «Код-ревью … три реальные находки»).

---

# Журнал решений

> Разделы ниже написаны по ходу работы. Упоминания `engine/linux.rs` /
> `engine/macos.rs` — сейчас это папки `engine/linux/` и
> `engine/macos/`; `macos-ext/` — удалён (iOS-часть переехала в `ios/`,
> нативная macOS-сборка убрана); «ветка `main` с Python-версией» — старое приложение,
> больше не поддерживается; `App.tsx` с тех пор разбит на экраны и хуки.

## Исходный план (устарел — см. обзор выше)

Цель на старте: один UI-кодбейс (Tauri 2 = Rust-backend + веб-фронтенд)
на Linux, Windows, macOS, Android, iOS вместо GTK4/libadwaita-приложения.
Windows и Android пока не начаты.

### Три слоя (исходный план)

1. **vroxcore (Go)** — протокольное ядро hysteria2 + TUN-обработка +
   directDomains-bypass. Источник: наш форк apernet/hysteria,
   `packaging/hysteria2-patch/` в ветке `main` (build.sh, bump.sh,
   direct-domains.patch, dnssniff.go, directmatch.go).

   Сейчас bypass на Linux сделан через `AF_PACKET`-сниффинг DNS на
   физическом интерфейсе + `SO_BINDTODEVICE` для прямого dial — оба
   механизма линуксовые и не компилируются на других ОС. До переноса на
   Windows/macOS/мобильные платформы нужно **один раз** переделать этот
   кусок в портируемом виде: матчинг домена прямо по пакетам, которые
   идут через TUN-fd (движок и так их видит), плюс платформенная точка
   подмены «исключить сокет из VPN»:
   - Linux: `SO_BINDTODEVICE` (как сейчас)
   - Windows: `IP_UNICAST_IF`
   - macOS: `IP_BOUND_IF`
   - Android: `VpnService.protect(socket)`
   - iOS: точку исключения предоставляет `NEPacketTunnelProvider`

2. **Платформенная интеграция** — как vroxcore встроен в ОС:
   - **Linux/Windows/macOS** — vroxcore как отдельный процесс,
     Tauri-термин "sidecar". Rust-backend (`app/src-tauri/src/engine.rs`)
     спавнит его и управляет — то же самое, что сейчас делает
     `core/tun_manager.py` в Python-версии. Привилегии — pkexec/UAC/
     osascript (переписать `core/privileged.py` на Rust), kill switch —
     nftables/WFP/pfctl соответственно.
   - **Android** — vroxcore собирается через `gomobile` в `.aar`,
     оборачивается Kotlin-классом `VpnService` (кастомный нативный
     плагин, не из коробки Tauri) — он владеет TUN-fd и кормит его в
     vroxcore. Kill switch/DNS — через `VpnService.Builder`.
   - **iOS** — vroxcore через gomobile/cgo в `.xcframework`, оборачивается
     Swift-кодом внутри `NEPacketTunnelProvider` — это отдельный
     Xcode-таргет (extension-процесс), webview Tauri туда физически не
     достаёт, никакого UI там нет. Жёсткий лимит памяти extension-процесса
     — нужно проверять, что vroxcore туда вписывается. Требует
     entitlement `com.apple.developer.networking.networkextension`.

3. **Tauri-shell (Rust + веб-фронтенд)** — общий UI для главного окна на
   всех платформах: статус, список серверов, настройки (ru-bypass,
   автозапуск, kill switch). Дёргает Rust-команды (`app/src-tauri/src/
   commands.rs`) через `invoke()` — это только control-plane
   (старт/стоп/статус), не сам трафик.

### Что НЕ становится общим из-за выбора Tauri

Kill switch, DNS-защита, эскалация привилегий и мобильная VPN-обвязка
(VpnService/NetworkExtension) платформо-специфичны независимо от UI-
фреймворка — это требование самой ОС. Общий UI закрывает только слой 3.

### Порядок платформ (исходный план; фактически: Linux → macOS → iOS)

Linux (этот скаффолд) → Windows → Android (первая платформа с настоящим
нативным VPN-плагином) → macOS → iOS (сложнее и менее обкатано — у Tauri
нет известного прецедента VPN-клиента на mobile, в отличие от Flutter/
Hiddify).

## Linux: статус скаффолда (на момент написания)

- `app/` — создан через `create-tauri-app` (React + TypeScript + pnpm),
  productName/identifier/version подогнаны под проект.
- Rust (`cargo`/`rustc` 1.93.1) и зависимости Tauri для Linux
  (`webkit2gtk`, `librsvg2`, `libsoup-3.0`, `libayatana-appindicator3`)
  установлены через apt. `pnpm tauri dev` собирается и открывает окно.
- **Sidecar подтверждён рабочим end-to-end**: бинарник vroxcore (наш
  форк hysteria2, скопирован из `packaging/hysteria2-patch/build/` как
  `app/src-tauri/binaries/vroxcore-x86_64-unknown-linux-gnu`,
  зарегистрирован в `tauri.conf.json` → `bundle.externalBin` и в
  `capabilities/default.json` → `shell:allow-execute`) реально
  запускается из Rust через `tauri-plugin-shell` и возвращает вывод во
  фронтенд. Команда `engine_version` (`commands.rs`) и кнопка
  «Проверить версию ядра» в `App.tsx` — рабочий пример этого пути.
  Бинарник НЕ закоммичен (добавлен в `.gitignore`) — для повторной
  сборки взять из GitHub Release `hysteria2-fork-v2.9.2-1` или пересобрать
  через `packaging/hysteria2-patch/build.sh`.
- **`connect`/`disconnect` подтверждены рабочими end-to-end на реальном
  сервере.** `engine.rs` копирует контракт `core/tun_manager.py`:
  `loosen-rp-filter` + `delete-tun` (best-effort, до спавна) через
  `pkexec privileged_helper.sh`, сам клиент — `pkexec <vroxcore> client
  --config <path>` через `app.shell().command(...)`, `disconnect` —
  `kill-hysteria TERM <config>` + `delete-tun` (kill по пути конфига,
  не по pid — pkexec отдаёт pid своей обёртки, а не настоящего
  root-процесса, см. комментарий в `kill-hysteria` в самом
  `privileged_helper.sh`). `EngineState` (Tauri managed state) хранит
  `CommandChild` + путь конфига под `Mutex`.
  Тестировалось вручную через кнопку в `App.tsx` с конфигом, уже
  сгенерированным старым Python-приложением (путь передаётся как
  параметр `connect`, как и задумано архитектурой) — реальное TCP/UDP
  через TUN, DNS-сниффер и directDomains (1773 домена geosite) все
  поднялись и проотключились чисто.
- **Важный найденный нюанс**: оба приложения (Python и Tauri) сейчас
  жёстко используют одно и то же имя интерфейса `tun-vroxory`. Если
  одновременно держать включёнными старое и новое приложение — второе
  ломает TUN-fd первого через `delete-tun` (поймали как "FATAL read
  tun: file descriptor in bad state" / "not pollable"). Это не баг
  Tauri-обвязки, а ожидаемое следствие двух VPN-клиентов на одно имя
  интерфейса — для реального параллельного запуска (например, тестов)
  потребуется развести имена интерфейсов.
- **Подписка и генерация конфига портированы и подтверждены рабочими.**
  `subscription.rs` — порт `core/subscription.py` (парсинг
  `hysteria2://` URI, base64-фоллбек, QUIC-параметры из `fm`,
  `Subscription-Userinfo`). `config_gen.rs` — порт `core/config_gen.py`
  (YAML для TUN-режима, резолв IP сервера для exclude-маршрутов,
  obfs/salamander, QUIC-секция). `connect` теперь принимает целиком
  `Server` (а не путь к файлу) и сам генерирует конфиг через
  `config_gen::generate_config`. Фронтенд: поле URL подписки → «Получить
  серверы» (`fetch_servers`) → выбор из `<select>` → «Подключиться».
  Проверено end-to-end на реальной подписке: список серверов, YAML
  совпадает по структуре с питоновским (включая QUIC-тюнинг и
  obfs/salamander), TUN поднимается и чисто гасится.
- **Geoip/geosite (ru_bypass) портированы.** `geoip.rs`/`geosite.rs` —
  порт `core/geoip.py`/`core/geosite.py`: встроенный снимок + обновление
  в `~/.config/vroxory-vpn/geoip|geosite` (тот же путь, что у Python-
  приложения). `config_gen::generate_config` принимает `ru_bypass: bool`
  и добавляет geoip-исключения в `ipv4Exclude`/`ipv6Exclude` +
  `directDomains` из geosite. Фронтенд: галочка + кнопки "Обновить
  geoip/geosite". Проверено на реальном подключении: 8627 IPv4-
  диапазонов, 1773 домена, `TUN direct domains enabled` + `DNS sniffer`
  в логах движка.
- **Настройки приложения портированы.** `settings.rs` — порт
  `core/settings.py`, читает/пишет ТОТ ЖЕ `~/.config/vroxory-vpn/
  settings.json`, что и Python-приложение — merge поверх дефолтов
  сохраняет чужие ключи (`kill_switch_enabled`, `autostart_enabled` и
  т.п.) нетронутыми. Фронтенд подгружает URL подписки/последний сервер/
  ru_bypass при старте через `useEffect`, сохраняет при изменениях.
  Проверено: перезапуск приложения восстанавливает всё без ручного
  ввода.
- **Резолвинг путей к ресурсам исправлен.** `resources.rs` —
  `app.path().resolve(_, BaseDirectory::Resource)` вместо
  `CARGO_MANIFEST_DIR` для `privileged_helper.sh` и встроенных снимков
  geoip/geosite (`engine.rs`, `geoip.rs`, `geosite.rs` теперь принимают
  `&AppHandle`). Работает одинаково в dev и в собранном приложении —
  относительные пути совпадают с `tauri.conf.json` → `bundle.resources`.
  Sidecar-бинарник (`vroxcore`) — отдельная конвенция (не "ресурс"):
  `engine::sidecar_binary_path()` сначала ищет рядом с текущим
  исполняемым файлом (так Tauri размещает `externalBin` в собранном
  приложении), иначе — в `src-tauri/binaries/` (dev-режим). Нужен
  путь, а не сразу запуск, поэтому `ShellExt::sidecar()` здесь не
  подходит — он сам спавнит процесс, а нам нужно сначала обернуть его
  в `pkexec`.

### Следующие шаги скаффолда (Windows не начат)

1. Windows — новый слой платформенной интеграции (sidecar остаётся, но
   привилегии через UAC вместо pkexec, kill switch через WFP вместо
   nftables, DNS через `netsh` вместо resolv.conf). `engine.rs` в
   текущем виде целиком про Linux, для Windows будет отдельный модуль,
   не обобщение этого.
2. Resource-резолвинг захардкожен на Linux-триплет
   (`vroxcore-x86_64-unknown-linux-gnu` в `engine.rs`) — при портировании
   на Windows/arm64 нужно либо прокинуть target triple через `build.rs`
   (`cargo:rustc-env=TARGET=...`), либо завести отдельные константы
   по платформе.

## macOS (ветка `macos-support`) — sidecar-путь опробован и удалён

Первая версия порта (sidecar-процесс + `osascript`-эскалация + pf
killswitch, аналог Linux-модели) была написана, затем реально собрана и
проверена на живом Mac — и сразу показала архитектурные болячки (TCC
блокирует привилегированный скрипт из ~/Documents, нет "пароль один раз
навсегда" как у polkit, pf-killswitch не подтверждён на живом трафике).
Решение: не чинить это точечно, а перейти на NetworkExtension сразу
(он и так обязателен для iOS) — см. раздел ниже. Sidecar-реализация
(`engine/macos.rs` в старом виде, `resources/privileged_helper_macos.sh`,
`pf-apply`/`pf-restore`, `osascript`-эскалация) удалена из кода целиком,
не оставлена под флагом "на всякий случай" — два параллельных backend'а
на одну платформу, из которых поедет только один, не имеет смысла
поддерживать. Если детали той реализации нужны для справки — смотреть
git-историю `engine/macos.rs` до коммита, убирающего sidecar.

Из той попытки осталось то, что не привязано к sidecar-модели и нужно
независимо от архитектуры VPN-слоя:
- `tauri.conf.json` → `bundle.macOS`: `minimumSystemVersion: "12.0"`,
  `hardenedRuntime: true`, `entitlements: "macos/entitlements.plist"`,
  `signingIdentity: null` (заполнить на Mac, либо через переменную
  окружения `APPLE_SIGNING_IDENTITY` при сборке).
- `macos/entitlements.plist` — `allow-jit`/`allow-unsigned-executable-
  memory` (требования Tauri/WebKit под hardened runtime) +
  `com.apple.developer.networking.networkextension` (нужен для NE,
  выдаётся Apple по отдельному запросу — статус запроса см. в проекте
  у того, кто ведёт Mac-сессию). `disable-library-validation` убран —
  был нужен только sidecar-бинарнику.
- Codesign + notarization (`xcrun notarytool submit ... --wait`, либо
  через `pnpm tauri build` с `APPLE_ID`/`APPLE_PASSWORD`/`APPLE_TEAM_ID`)
  — общий шаг, не зависящий от sidecar/NE.

### iOS и macOS теперь делят одну архитектуру — не "ещё одна платформа"

На iOS привилегированных процессов и sidecar-бинарников для обычных
приложений не бывает вообще — VPN там можно сделать только через
`NEPacketTunnelProvider`. Раньше в этом документе iOS планировался как
отдельная задача "на потом", после отдельного macOS-пути. С переходом
macOS на NetworkExtension это уже не два проекта, а один — см. раздел
ниже про конкретный статус по фазам.

## macOS → NetworkExtension — решение принято, переход начат

Живое тестирование sidecar+osascript+pf-подхода (удалён из кода, см.
раздел выше) показало: архитектурно работает, но упирается в TCC
(`osascript ... with administrator privileges` не может выполнить файл
из ~/Documents/~/Desktop/iCloud Drive — был обойдён стейджингом в /tmp),
нет "пароль один раз навсегда" как на Linux, и pf-killswitch остаётся
неподтверждённым на живом трафике. Решение (принято в разговоре с
пользователем): не
чинить эти болевые точки точечно, а перейти на `NEPacketTunnelProvider`
— тот же механизм, который и так обязателен для iOS (см. раздел выше),
общая инвестиция для обеих платформ. Полный план (фазы 0-7, оценка
трудоёмкости, открытые вопросы) — `hazy-jumping-owl.md`, живёт локально
на машине, где его сделали (не часть репозитория, личный план-файл).

Статус по фазам плана:

- **Фаза 0 (спайк) — пройдена, на реальном Mac.** `gomobile bind
  -target macos` собрал `.xcframework` из тестового пакета с
  byte-slice сигнатурами (`[]byte` → `NSData*`, ошибки → `NSError**`)
  поверх `core/client` форка — главный архитектурный риск (жизнеспособность
  gomobile-границы) подтверждён. Замер памяти: ~24.4MB RSS для
  client+QUIC+TLS стека без directDomains (он на NE-пути не нужен, см.
  Фазу 3 ниже) — есть запас под лимиты NE-процесса.
- **Фаза 1 (вынос Go-логики) — начата, на Linux.** Новый пакет
  `packaging/hysteria2-patch/netunnel/` (копируется в `app/internal/
  netunnel/` тем же `build.sh`, что и `directmatch`/`dnssniff`):
  - `virtual_tun.go` — `virtualTun`, реализация интерфейса `tun.Tun` из
    `apernet/sing-tun` (`io.ReadWriter` + `N.VectorisedWriter` + `Close`)
    БЕЗ настоящего файлового дескриптора — пакеты ходят через каналы.
    Подтверждено чтением исходников sing-tun: `tun.NewSystem` (gVisor-
    стек) работает только через интерфейс `Tun`, не привязан к тому,
    как тот получает байты — `tun.New()` (создание настоящего
    устройства) можно не вызывать вообще.
  - `handler.go` — `relayHandler`, релей-логика (`HyClient.TCP`/`UDP` +
    `io.Copy`) скопирована из `app/internal/tun/server.go::tunHandler`
    (не импортирована — тот тип unexported в своём пакете). directDomains
    сюда НЕ перенесён осознанно.
  - `netunnel.go` — `StartTunnel(configJSON)`/`WritePacket`/`ReadPacket`/
    `Stop` — методы только на `[]byte`/строках (требование gomobile bind).
    `Config` — минимальный JSON (server/auth/sni/insecure), БЕЗ obfs/
    QUIC-тюнинга из `config_gen.rs` — полный паритет полей не сделан,
    сначала проверялась сама архитектура.
  - Проверено: `go build`/`go vet` чисто, причём весь `build.sh`
    прогнан с нуля (свежий клон апстрима) — компилируется на реальных
    типах `sing-tun`/`hysteria/core/client`, не на угаданных сигнатурах.
  - **Проверено на реальном Mac: `gomobile bind -target macos` И
    `-target ios`** дают полный `.xcframework` с заголовком, где
    `StartTunnel`/`TunnelHandle.readPacket/writePacket/stop` видны Swift
    ровно как задумано (`[]byte` → `NSData*`, ошибки → `NSError**`).
    При этом нашёлся и исправлен реальный баг: путь `app/internal/
    netunnel` не собирался через `gomobile bind` — Go запрещает импорт
    `internal/`-пакетов кодом снаружи дерева модуля-владельца, а
    `gomobile bind` генерирует свою wrapper-package во ВРЕМЕННОМ отдельном
    модуле, то есть снаружи. Фикс: `build.sh` теперь копирует в
    `app/netunnel` (не `app/internal/netunnel`) — сам netunnel всё ещё
    может импортировать `app/internal/utils` (он остаётся в дереве
    модуля `app/v2`), просто сам не помечен `internal`. Экспортированные
    `Config`/`ObfsConfig`/`BandwidthConfig`/`CongestionConfig` гомобайл
    забиндил как Obj-C классы с предупреждениями "skipped field" для
    вложенных структур/`uint32` — не блокирует ничего, потому что
    реальный публичный API работает через JSON-строку
    (`NetunnelStartTunnel(configJSON, &error)`), а не через прямую
    конструкцию `Config` из Swift.
  - ⚠ Ещё не проверено: реальный packet round-trip через
    `NEPacketTunnelFlow` (нужен Xcode-таргет, см. Фазу 2 ниже),
    throughput/GC-нагрузка при реальной скорости пакетов.
- **Фаза 2 — пройдена на реальном Mac, end-to-end до уровня реального
  сетевого пакета.** Новая структура `macos-ext/` (не часть Tauri-сборки,
  отдельный Xcode workspace):
  - `project.yml` + `xcodegen` — два таргета: `VroxVPNHost` (голый
    тест-харнесс, NSWindow с кнопками Connect/Disconnect через
    `NETunnelProviderManager`, НЕ продакшен-UI) и `VroxTunnelExtension`
    (настоящий `.appex`, `NEPacketTunnelProvider`).
  - `build-go-framework.sh` — прогоняет `packaging/hysteria2-patch/
    build.sh` (тот же клон форка) и `gomobile bind -target macos` поверх
    `app/netunnel`, кладёт `.xcframework` в `macos-ext/Frameworks/`
    (build-артефакт, не коммитится).
  - `PacketTunnelProvider.swift` — `startTunnel` зовёт
    `NetunnelStartTunnel`, поднимает `NEPacketTunnelNetworkSettings`,
    дальше два цикла: `packetFlow.readPackets` → `TunnelHandle.
    writePacket` (входящие пакеты в Go) и фоновый поток с блокирующим
    `TunnelHandle.readPacket` → `packetFlow.writePackets` (исходящие из
    Go). `killswitch` (`includeAllNetworks`) — свойство
    `NETunnelProviderProtocol` в хосте, не `NEPacketTunnelNetworkSettings`
    в расширении (это разные объекты, спутать легко).

  **Реально собрано, подписано настоящим Developer ID
  (`com.apple.developer.networking.networkextension` entitlement уже
  выдан Apple) и запущено через `NETunnelProviderManager` на живом Mac.**
  Лог системы (`nesessionmanager`/`neagent`) подтвердил: профиль VPN
  регистрируется, ОС запускает `.appex`, `utun`-интерфейс реально
  поднимается с IPv4/IPv6/DNS-настройками от `setTunnelNetworkSettings`,
  Go-код реально пытается открыть UDP-сокет и отправить пакет на
  сконфигурированный сервер. Дальше упирается только в тестовый
  placeholder-конфиг (`127.0.0.1:1`/недостижимый порт) — то есть весь
  путь Swift→Go→gVisor→sandbox подтверждён, не догадка.

  Попутно найдены и исправлены три реальные проблемы (не очевидны
  заранее, фиксирую для будущих похожих задач):
  1. **`@main`/`@NSApplicationMain` не сработали** на этой связке Xcode/
     Swift для голого `NSApplicationDelegate`-класса без storyboard
     (`applicationDidFinishLaunching` ни разу не вызывался — подтверждено
     файловым лог-выводом, не предположение). Фикс — явный `main.swift`:
     `NSApplication.shared.delegate = AppDelegate(); NSApplicationMain(...)`.
     Это в свою очередь конфликтует с Xcode-фичей "debug dylib" (быстрая
     инкрементальная пересборка через alias `_main` →
     `__debug_main_executable_dylib_entry_point`) — пришлось добавить
     `ENABLE_DEBUG_DYLIB: NO` в `project.yml`. Касается только
     тест-харнесса (`VroxVPNHost`), не самого расширения.
  2. **Свободные C-функции gomobile не мостятся в Swift `throws`.**
     Автомост `NSError**` → `throws` у Swift-импортёра Objective-C
     работает только для ObjC-методов класса (`TunnelHandle.writePacket/
     readPacket/stop` — методы, там `try` работает нормально), но НЕ для
     `FOUNDATION_EXPORT`-функций верхнего уровня (`NetunnelStartTunnel`) —
     для них нужен явный `NSErrorPointer`. Имя Swift-модуля для `import`
     — `GoNetunnel` (из имени `.xcframework`), не `Netunnel` (имя
     Go-пакета) — видно из `module.modulemap` внутри фреймворка.
  3. **App Sandbox NE-расширения требует ДВА network-entitlement'а, не
     один.** `com.apple.security.network.client` покрывает только
     `network-outbound` (исходящий `connect`) — для UDP-сокета этого не
     хватает, потому что `net.ListenUDP` делает `bind()` на локальный
     эфемерный порт даже в чисто клиентском режиме, а это отдельная
     категория `network-bind`, требующая `com.apple.security.network.
     server`. Без него — `kernel(Sandbox) deny(1) network-bind
     local:*:0`, ошибка не из Go/gomobile слоя, а из ядра, видна только
     через `log show` с фильтром по `sandboxd`/`kernel`, в логе самого
     расширения — просто "operation not permitted" без объяснения, какое
     именно действие запрещено.

  IPv4/IPv6-определение протокола в `packetFlow.writePackets` исправлено
  сразу (читает верхний нибл первого байта пакета, 4 или 6) — изначально
  было захардкожено на `AF_INET`, что молча ломало бы весь IPv6-трафик.

  ⚠ Не проверено (нужен реальный hysteria2-сервер + время понаблюдать
  под нагрузкой): throughput/GC-нагрузка при реальной скорости пакетов,
  поведение `includeAllNetworks` при принудительном падении расширения
  (fail-open vs fail-closed — открытый вопрос Фазы 4 плана).
- **Фаза 1 продолжена — паритет конфига.** `netunnel.Config` теперь
  покрывает sni/insecure/pinSHA256/obfs(salamander)/bandwidth/congestion
  — то же подмножество, что `config_gen.rs` строит для YAML. Сознательно
  НЕ перенесено: quic-тюнинг (`Server.quic` в subscription.rs — поля вида
  `maxIdleTimeout`, ожидающие строку "30s"; `encoding/json` не парсит
  `time.Duration` из строк так же просто, как mapstructure/viper в
  YAML-пути — не стал угадывать) и gecko-obfs (экспериментален в самом
  upstream hysteria2).
- **Фаза 3 (`excludedRoutes` вместо DNS-сниффинга) — начата, но план
  скорректирован после проверки чисел.** Исходная идея (резолвить домены
  из `geosite::get_ru_domains()` в IP заранее, при генерации конфига) не
  учитывала, что там ~1736 доменов — массовый блокирующий DNS-резолв
  такого объёма на каждый connect означал бы реальные секунды задержки и
  кучу таймаутов (часть записей geosite — суффиксы, не сами резолвящиеся
  имена). Сделано: `config_gen::generate_excluded_routes()` — только
  статическая часть (IP сервера + приватные диапазоны + RU-geoip CIDR),
  без доменов. Домены из RU-bypass (для CDN, которые под geoip не
  попадают) — пока БЕЗ решения: вероятный путь — не сниффинг на отдельном
  физическом интерфейсе (как `dnssniff_linux.go`), а наблюдение прямо в
  `relayHandler.NewPacketConnection` самого `netunnel` (под NE DNS-трафик
  идёт через наш relay, NE не вырезает порт 53 из тоннеля так, как делает
  sing-tun AutoRoute на Linux) — но чтобы реально исключить разрешённый
  IP из тоннеля ПОСЛЕ старта, нужен Go→Swift callback (повторный вызов
  `setTunnelNetworkSettings` с обновлённым `excludedRoutes`), которого
  нет и не спроектирован — гадать про него с одной стороны (Go, без
  реального NE) смысла не было.
- **Фаза 5 (JSON-конфиг вместо YAML-на-диске) — начата.**
  `config_gen::generate_provider_config_json()` строит то же подмножество
  полей, что `generate_config()` для YAML, в виде `serde_json::Value` (не
  пишет на диск — под NE конфиг уходит в `NETunnelProviderProtocol.
  providerConfiguration` в памяти). Есть unit-тест, сверяющий имена полей
  буква-в-букву с json-тегами `netunnel.Config` — несовпадение здесь не
  поймает ни одна из сторон по отдельности, раз Go и Rust собираются и
  тестируются независимо.
- Обе новые функции (`generate_excluded_routes`, `generate_provider_config_json`)
  помечены `#[allow(dead_code)]` — вызывающего кода пока нет, потребитель
  это будущий control-bridge в `engine/macos.rs` (см. ниже).

Деление работы: Go/Rust-сторона (Фазы 1, 3 частично, 5) — на любой
машине с Go/Rust, без Xcode. Xcode/Swift/codesign/entitlement-сторона
(Фазы 0 остаток, 2, 6) — только на Mac. **Без `connection_backend`-
тоггла** — см. ниже, почему.

### Sidecar-модель удалена сразу, не оставлена под флагом

Когда решили перейти на NE, первый порыв был оставить старый sidecar-
путь живым под настройкой `connection_backend: legacy | network_extension`
"на всякий случай" (вдруг entitlement от Apple не дадут или затянут).
Отклонено: это ровно то бессмысленное наслоение, которого нужно
избегать — два backend'а на одну платформу, поддерживать оба вечно,
хотя ехать будет только один. Старый код удалён немедленно (см. раздел
"sidecar-путь опробован и удалён" выше), без флага.

### Абстракция `ActiveConnection`/`ConnectionHandle` (engine.rs)

При удалении sidecar-кода на macOS нашлась реальная утечка абстракции:
`ActiveConnection.child` был жёстко типизирован как `CommandChild`
(хэндл процесса) — общий для Linux и (старого) macOS, потому что оба
были sidecar-моделью. Под NE никакого процесса, который мы сами
породили, не существует вообще (тоннель живёт в `.appex`, управляемом
ОС) — поле `child: CommandChild` для этого случая физически не имеет
смысла.

Исправлено: `engine::ConnectionHandle` — platform-specific type alias
(`CommandChild` на Linux, `()` на macOS), `ActiveConnection.handle:
ConnectionHandle` вместо `.child: CommandChild`. `commands.rs` теперь
`let _ = conn.handle` (не `drop(conn.handle)` — `()` на macOS это
`Copy`-тип, явный `drop()` на нём триггерит компиляторский warning,
`let _ =` работает идентично на обеих платформах без warning'а) —
работает одинаково для обоих типов, не зная, что конкретно держит.
Проверено `cargo check`/`cargo build`/`cargo test` на реальном Mac (см.
раздел про control-bridge ниже) — все типы реально проверены компилятором,
не угадывались.

### Control-bridge к NEVPNManager — реализован, Rust напрямую, без Swift-CLI

Открытый вопрос выше ("когда появится рабочий NE-мост, обобщить
connect_inner") закрыт. **Готовый крейт `objc2-network-extension`
существует** (генерируется из заголовков NetworkExtension.framework,
не пришлось писать ручные `extern_class!`/`msg_send!` биндинги, как
предполагалось на момент написания плана) — добавлен как
target-specific зависимость (`[target.'cfg(target_os = "macos")'.
dependencies]` в `Cargo.toml`, вместе с `objc2`/`objc2-foundation`/
`block2`).

`engine/macos.rs` теперь реально реализует `spawn_client`/`kill_client`
через `NETunnelProviderManager`/`NETunnelProviderProtocol`/
`NEVPNConnection`:
- `load_or_create_manager_blocking` — `loadAllFromPreferencesWithCompletionHandler`,
  берёт `firstObject` или создаёт новый (конфигураций нашего приложения
  всегда максимум одна).
- `spawn_client` строит `NETunnelProviderProtocol` (providerBundleIdentifier
  = `com.vroxory.vpn.tunnel`, должен совпадать с `PRODUCT_BUNDLE_IDENTIFIER`
  в `macos-ext/project.yml`; `includeAllNetworks = true` — killswitch,
  см. Фазу 4), `providerConfiguration` = словарь с `configJSON` (из
  `config_gen::generate_provider_config_json`) + `ipv4Exclude`/
  `ipv6Exclude` (из `config_gen::generate_excluded_routes`, который для
  этого выведен из `#[allow(dead_code)]` в `#[cfg(target_os = "macos")]`
  — реальный потребитель появился), сохраняет (`saveToPreferences`),
  перезагружает (`loadFromPreferences`) и стартует
  (`connection().startVPNTunnelAndReturnError()`).
- `kill_client` грузит manager заново по bundle ID и зовёт
  `connection().stopVPNTunnel()` — не держит сквозную ссылку на manager
  между connect/disconnect, оба раза перезагружает из system preferences
  (надёжнее при перезапуске приложения между connect/disconnect).

**Реальная архитектурная проблема, найденная и решённая:**
`Retained<NETunnelProviderManager>` и `block2::RcBlock` — НЕ `Send`, а
Tauri требует `Send`-future от `async fn` команд
(`#[tauri::command] async fn connect`). Попытка использовать
`tokio::sync::oneshot` + `.await` напрямую внутри `async fn` с этими
типами на стеке между await-точками не компилируется (`future cannot be
sent between threads safely`). Решение: вся objc2-логика синхронна
(`std::sync::mpsc` вместо `tokio::sync::oneshot`, обычный блокирующий
`recv()` вместо `.await`) и целиком выполняется на одном потоке через
`tauri::async_runtime::spawn_blocking` — снаружи `spawn_client` остаётся
`async fn` (для паритета сигнатуры с Linux), но await пересекает только
`JoinHandle<Result<...>>`, чей результат — `Send`-типы (`()`/`String`),
сами objc2-объекты никогда не пересекают границу await. NE
completion-блоки вызываются на главном потоке (run loop приложения) —
блокирующий поток просто ждёт на `recv()`, не мешая GUI.

**Заодно закрыт *другой* открытый вопрос** ("connect_inner всегда
сначала пишет YAML-файл, под NE так не получится"): общая сигнатура
`engine::spawn_client` изменена с `(app, config_path: &str)` на
`(app, server: &Server, ru_bypass: bool) -> Result<(ConnectionHandle,
String), String>` — каждая платформа теперь сама решает, писать файл на
диск (Linux: `config_gen::generate_config` переехал ИЗ `commands.rs`
ВНУТРЬ `engine::linux::spawn_client`, поведение Linux не изменилось,
просто генерация конфига теперь на один уровень глубже) или строить
JSON в памяти (macOS). `kill_client`-сигнатуру трогать не понадобилось
— она и так была достаточно общей (строка — на Linux путь к файлу, на
macOS просто игнорируется).

Проверено на реальном Mac: `cargo build`/`cargo test` чисто (0
warnings), `pnpm tauri dev` запускается и не падает с новым кодом в
`engine/macos.rs` на старте (`cleanup_orphans`/`ensure_polkit_rule` —
no-op, как и раньше, просто теперь через реально подключённый модуль, а
не функции-заглушки).

⚠ Не проверено живым подключением к настоящему hysteria2-серверу через
сам Tauri-UI (только через тест-харнесс `macos-ext/VroxVPNHost`, см.
Фазу 2) — следующий логичный шаг проверки, не архитектурный риск.

### Живой тест через настоящий Tauri-UI — найден и исправлен критический баг с includeAllNetworks

Сделано: `.appex` встроен в реальный `vrox.vpn.app` (собран через `pnpm
tauri build --debug`), подписан вручную через `macos-ext/embed-into-
tauri-app.sh` (Tauri сам не подписывает с реальным entitlement —
`signingIdentity: null` даёт ad-hoc подпись без entitlements вообще,
скрипт переподписывает целиком тем же Developer-сертификатом и
провижининг-профилем, которые уже получил Xcode при сборке
`macos-ext`). По пути всплыли и решены:

- **AMFI убивал процесс при запуске**: `kernel: ... Hardened Runtime
  relaxation entitlements disallowed on System Extensions`. Apple
  запрещает сочетать `com.apple.developer.networking.networkextension`
  с любым hardened-runtime relaxation entitlement
  (`allow-jit`/`allow-unsigned-executable-memory`/
  `disable-library-validation`) на одном бинарнике. Убраны оба
  relaxation-entitlement'а из `macos/entitlements.plist` главного
  приложения — WKWebView продолжает работать нормально без них (JIT для
  JS выполняется в отдельном XPC-процессе `com.apple.WebKit.WebContent`
  со своими entitlements, не нашего бинарника это не касается;
  проверено: окно открывается, фронтенд рендерится).
- **Реальный коннект через настоящий UI — найден критический баг,
  потребовавший ДВУХ перезагрузок Mac, прежде чем причина стала ясна.**
  `includeAllNetworks = true` (killswitch, `engine/macos.rs::
  spawn_client_blocking` и тест-харнесс `AppDelegate.swift`) блокирует
  ВЕСЬ исходящий трафик системы сразу при переходе VPN-соединения в
  "Connecting" — ДО того, как `setTunnelNetworkSettings` вызван внутри
  расширения или `startTunnel` завершился успехом. `netunnel` сам
  устанавливает UDP-соединение к hysteria2-серверу ВНУТРИ `StartTunnel`
  (`singleUseConnFactory.New` → `net.ListenUDP`/`net.DialUDP`) — то есть
  собственный исходящий трафик тоннеля тоже попадает под этот же
  захват, и сам тоннель никогда не может подняться (chicken-and-egg).
  Внешне это выглядело как: приложение "подключается", весь интернет на
  Mac пропадает целиком (не только в приложении), обычное отключение
  через `scutil --nc stop`/System Settings не восстанавливало сеть.
  Подтверждено документацией/практикой Apple — известная, открыто
  обсуждаемая проблема, не баг этого кода: [Apple Developer Forums
  thread 677102](https://developer.apple.com/forums/thread/677102),
  [wireguard-apple mailing list о том же](https://www.mail-archive.com/wireguard@lists.zx2c4.com/msg06703.html).
  **Исправлено: `includeAllNetworks` убран целиком** — и из
  `engine/macos.rs`, и из тест-харнесса. Killswitch без него слабее
  (только `includedRoutes=[default]` в `NEPacketTunnelNetworkSettings`,
  работает только ПОСЛЕ удачного подключения, не защищает на время
  самого коннекта) — пересмотреть отдельно, когда remote relay
  подтверждён рабочим без этого флага; не делать это вслепую повторно.
- После фикса DNS-резолвинг хоста сервера также перенесён из `netunnel`
  (внутри песочницы расширения) в `config_gen::
  generate_provider_config_json` (Rust, обычный несэндбоксенный
  процесс) — отдельно от проблемы `includeAllNetworks`, но обнаружено в
  той же серии живых тестов: `net.ResolveUDPAddr` внутри App Sandbox
  расширения зависал на ~30с и проваливался ("no such host"). `server`
  в JSON-конфиге теперь резолвленный IP, не hostname; `sni` остаётся
  оригинальным именем (нужен для TLS, не для адреса сокета).

### Следующий живой тест — два новых бага, не связанных с includeAllNetworks

После фикса `includeAllNetworks` интернет на Mac больше не пропадал
целиком — главный риск закрыт. Но всплыли два отдельных бага:

- **Disconnect вешал ВСЁ приложение намертво** (не только кнопку), хотя
  VPN на уровне ОС реально отключался (`scutil --nc list` показывал
  Disconnected). Причина: `disconnect` — обычная синхронная
  Tauri-команда, вызывала `kill_client` прямо на своём потоке.
  `kill_client` внутри блокируется на `rx.recv()`, ожидая
  completion-callback от `loadAllFromPreferencesWithCompletionHandler`
  — а тот callback приходит через главный run loop. Если поток
  диспетчера команд Tauri и есть главный поток — он ждёт callback,
  который не может быть доставлен, потому что run loop на этом же
  потоке не крутится (тот же паттерн, который уже был решён для
  `connect` через `spawn_blocking`, просто не применён к `disconnect`).
  **Исправлено**: `disconnect`/`kill_client` стали `async` +
  `spawn_blocking` на обеих платформах (на Linux не дедлок, но всё
  равно лишнее удержание потока на ~3с блокирующего опроса —
  исправлено для единообразия сигнатур).
- **UI показывал "подключено" даже когда тоннель не поднялся.**
  `startVPNTunnelAndReturnError()` подтверждает только то, что ОС
  ПРИНЯЛА запрос на старт (переход в `.Connecting`) — не то, что
  `startTunnel` внутри расширения реально завершился успехом. Если
  `netunnel.StartTunnel` падает (например, хендшейк с сервером не
  проходит — см. ниже), `spawn_client` всё равно возвращал `Ok`, и
  Rust-сторона никогда не узнавала о реальном провале — состояние
  навсегда оставалось `Connected` в UI. На Linux аналогичный баг был
  закрыт раньше через проверку "процесс не умер в первые 1.5с"; на
  macOS процесса, который мы породили, не существует, поэтому источник
  правды — `NEVPNStatus`, не PID.
  **Исправлено**: `spawn_client` теперь регистрирует наблюдателя на
  `NEVPNStatusDidChangeNotification` через `NSNotificationCenter` и
  ждёт терминального статуса (`.Connected` — успех, `.Disconnected`/
  `.Invalid` — провал) с таймаутом 25с, прежде чем вернуть результат
  Tauri-команде. После успешного коннекта регистрируется второй,
  долгоживущий наблюдатель (`watch_for_unexpected_disconnect`) — если
  статус позже сам перейдёт в `Disconnected`/`Invalid`, пока состояние
  ещё `Connected`, эмитит `vpn-disconnected-unexpectedly`, как и на
  Linux (тот же контракт с фронтендом, источник события другой — NE
  статус, не выход процесса).

При этом самом тесте подтвердилось: хендшейк к `speed.vroxory.com`
по-прежнему не проходит с этой сети (`timeout: no recent network
activity`) — ICMP-пинг и UDP/443 reachability проходят нормально, но
сам QUIC-хендшейк нет. Та же проблема, что была зафиксирована в начале
работы над macOS-портом на sidecar-пути — внешняя, не связана с
переходом на NE. Не проверено: работает ли реальный коннект с другой
сети (мобильный хотспот) — следующий шаг, не часть этой сессии.

⚠ Дальше (после этих фиксов) ещё не проверено живым кликом —
осторожность после двух потерь интернета оправдала себя: каждый раунд
живого теста находил по новому реальному багу. Следующая попытка —
с этими тремя фиксами одновременно (includeAllNetworks убран, disconnect
не виснет, статус коннекта подтверждается реально).

### `tun.NewSystem` оказался не gVisor — найдено и переписано на настоящий gVisor

Со статусом "тоннель не поднялся" (после фиксов выше — честный провал,
не молчаливая ложь в UI) вскрылась причина: `netunnel.StartTunnel`
падал на `listen tcp4 100.100.100.101:0: bind: can't assign requested
address` — буквально на старте стека, не на хендшейке. Это вскрыло
фундаментальную, а не временную проблему: `tun.NewSystem` из форка
`apernet/sing-tun`, который весь Фазой 1 в коде и комментариях называли
"gVisor netstack" — на деле это **"System stack"**: он открывает
настоящий TCP-listener ОС, забинденный на IP виртуальной подсети, и
работает только если у настоящего TUN-устройства этот IP реально
назначен ядром (как на Linux/Windows sidecar-пути). У нашего
виртуального TUN под NE (просто Go-каналы, без файлового дескриптора)
такого IP в системе нет — бинд падает гарантированно, не из-за сети.
Настоящий gVisor (`tun.NewGVisor`) в этом форке `sing-tun` **вырезан
целиком** — там голая заглушка с ошибкой "gVisor is not supported in
this fork" (подтверждено чтением исходников и git-историей: в
оригинальном `sagernet/sing-tun` gVisor есть, в `apernet`-форке,
который тащит hysteria2, — нет, и версии разошлись слишком далеко
(v0.2.6 vs v0.8.x), чтобы просто подменить зависимость).

**Исправлено: подключили `gvisor.dev/gvisor` напрямую, без обёртки
sing-tun.** Тот же подход, что использует wireguard-go в своём
netstack-режиме:
- `virtual_tun.go` — `channel.Endpoint` (`gvisor.dev/gvisor/pkg/tcpip/
  link/channel`) вместо `tun.Tun`: пакеты ходят через `InjectInbound`/
  `ReadContext`, версия IP (4/6) определяется по старшему ниблу первого
  байта.
- `netunnel.go::StartTunnel` — вручную собирает `stack.Stack`
  (ipv4/ipv6 + tcp/udp протоколы), один NIC с `PromiscuousMode`/
  `Spoofing` (нужно для точки-точки "тоннель в одно лицо" — через
  единственный NIC идёt трафик к любым адресам назначения, не только к
  собственному IP), регистрирует `tcp.Forwarder`/`udp.Forwarder` вместо
  `tun.Handler`.
- `handler.go` — те же `tcp.ForwarderRequest`/`udp.ForwarderRequest` →
  `gonet.NewTCPConn`/`NewUDPConn` → `io.Copy`-relay в `HyClient.TCP`/
  `UDP()`, логика relay не изменилась, изменилась только точка входа
  (раньше sing-tun's `tun.Handler`, теперь gVisor forwarder).

**gvisor.dev/gvisor через `go get @latest` — ненадёжно, нужен
конкретный пин.** `@latest` зарезолвился в снэпшот с конфликтом
package-имён в `pkg/tcpip/stack` (`bridge_test.go` объявлен как
`package bridge_test`, а не `stack_test` — судя по всему, у них так
организовано во внутреннем Bazel-сборщике, который этого не замечает,
но `go build`/`go vet` ломает железно). Зафиксировано на коммите
`v0.0.0-20260224225140-573d5e7127a8` — это не угаданная версия, а
ровно то, что использует в проде `tailscale.com` (проверено через их
публичный `go.mod` на pkg.go.dev/proxy.golang.org). Также пришлось
поднять `go.work` апстрима hysteria2 с `go 1.24.0` до `1.26.4` —
gvisor этой версии требует более новый Go; `build.sh` теперь делает это
автоматически после клона (`go work edit -go=1.26.4`), сам файл не
наш и перегенерируется при каждой сборке заново.

Проверено: `go build`/`go vet ./netunnel/...` чисто, `gomobile bind
-target macos` собирает `.xcframework` без ошибок, `.appex` собирается
и подписывается в Xcode.

### Живое подключение — туннель реально работает; найден и исправлен последний баг (DNS)

Серия живых тестов нашла и закрыла ещё три проблемы подряд:

1. **Race condition в подтверждении статуса.** `wait_for_connect_result_blocking`
   читал `connection.status()` сразу после `startVPNTunnelAndReturnError()`
   и доверял этому значению так же, как статусам из уведомлений — система
   не успевала обновить статус с прошлого `.Disconnected` на
   `.Connecting`, и код мгновенно проваливал попытку на устаревшем
   статусе (~2.5с на каждой попытке, "Stop command received" сразу после
   "Calling startTunnelWithOptions" в логе расширения), сам же вызывая
   disconnect. Исправлено: начальный статус не считается провалом,
   только статус, пришедший ЧЕРЕЗ уведомление.
2. **`StartTunnel` иногда зависал на много дольше дефолтного
   `MaxIdleTimeout=30с`** без ошибки и без успеха (наблюдалось 90+с
   тишины). `client.NewClient` не принимает `context`, добавлен внешний
   таймаут 20с через горутину — best-effort страховка, не гарантия (сама
   горутина продолжает висеть в фоне, `context` туда не пробросить).
3. **DNS не резолвился через тоннель — главная находка.** Диагностика
   через `curl` (не `ping` — см. ниже) показала: `curl https://1.1.1.1`
   (по IP) через тоннель — успех, реальный HTTPS-ответ от Cloudflare
   через немецкий edge; `curl https://api.ipify.org` (по имени) —
   `Could not resolve host`. Причина: `NEPacketTunnelNetworkSettings`
   никогда не получал `dnsSettings` — системный резолвер продолжал
   слать запросы на оригинальный (обычно приватный) DNS, недостижимый
   через тоннель. **Исправлено**: `settings.dnsSettings = NEDNSSettings
   (servers: ["1.1.1.1", "8.8.8.8"])` в `PacketTunnelProvider.swift` —
   публичные резолверы достижимы через тот же `udpForwarderHandler`
   (для gVisor-стека порт 53 не отличается от любого другого UDP).

**Побочная находка при диагностике**: `ping` (ICMP) **всегда** будет
показывать "нет сети" через этот тоннель, даже когда всё реально
работает — наш gVisor-стек регистрирует только `tcp.NewProtocol`/
`udp.NewProtocol`, ICMP не поддержан и не обрабатывается вообще. Для
проверки реальной связности через тоннель использовать `curl`/`nc`, не
`ping`. Добавление ICMP в gVisor-стек (если понадобится для будущей
"проверки соединения" в UI) — отдельная, не критичная задача.

Проверено вживую: реальный hysteria2-сервер (`speed.vroxory.com:443`,
немецкий узел), реальный HTTPS-трафик через тоннель, подтверждённый
по `cf-ray` заголовку Cloudflare (Frankfurt edge — ожидаемо для
немецкого VPN-сервера).

### Код-ревью всего написанного за сессию по macOS NE — три реальные находки

После того как тоннель заработал, прогнан отдельный ревью-проход по
`netunnel/*.go`, `engine/macos.rs`, `PacketTunnelProvider.swift`. Найдено
и исправлено три проблемы стабильности (не блокеры — всё уже работало,
но накапливали бы утечки/мусор при длительном использовании):

1. **UDP-relay без idle-таймаута** (`netunnel/handler.go`). Каждый
   уникальный UDP-поток (DNS-запросы создают их пачками — на каждый
   запрос новый эфемерный порт) держал две горутины + gVisor-endpoint
   НАВСЕГДА, до полной остановки тоннеля — раньше эту логику закрывал
   `udpnat.New(udpTimeout, ...)` внутри sing-tun's System stack, при
   переходе на прямой gVisor (см. выше) она потерялась. Исправлено:
   `SetReadDeadline` на 60с, сбрасывается на каждый успешный пакет —
   тот же подход, что и был неявно через sing-tun.
2. **Наблюдатель за неожиданным разрывом тёрялся навсегда на каждый
   connect** (`engine/macos.rs::watch_for_unexpected_disconnect`). Был
   `mem::forget` и на блок, и на токен — за сессию с несколькими
   циклами connect/disconnect (как сегодня) накапливались наблюдатели,
   которые продолжали жить и реагировать на статусы уже совсем других
   соединений. Исправлено: наблюдатель сам себя снимает
   (`removeObserver_name_object`) при первом же реальном разрыве — токен
   хранится в `Arc<Mutex<>>`, не `Rc<RefCell<>>` (последний не годится:
   запись происходит на `spawn_blocking`-потоке, чтение/обнуление —
   внутри блока на главном потоке, а `RefCell`'овский флаг занятости не
   атомарный — настоящая гонка между двумя ОС-потоками, в отличие от
   самого objc2-объекта, который безопасен через ARC).
3. **`pumpInbound` без условия выхода** (`PacketTunnelProvider.swift`).
   В отличие от `pumpOutbound` (у которого есть `while let handle =
   tunnelHandle`), `pumpInbound` безусловно перевооружал себя
   (`self.pumpInbound()` в конце каждого вызова) даже после
   `stopTunnel()`/`tunnelHandle = nil`. Исправлено: проверка
   `tunnelHandle != nil` перед перевооружением.

Не исправлено осознанно (не блокер, отдельная задача при необходимости):
`channel.Endpoint`'s исходящая очередь на 256 пакетов молча роняет
новые пакеты при переполнении (`channel.go::queue.Write`, `default:
p.DecRef()`) — нет ни backpressure, ни логирования дропов. Под обычной
нагрузкой не проявлялось, но при устойчиво высоком throughput могло бы
давать необъяснимые потери пакетов без единого следа в логах.

### Статистика трафика в UI (паритет с Python core/stats.py)

Python-версия читала rx/tx байты прямо с TUN-интерфейса
(`/proc/net/dev`, см. `core/stats.py` в ветке main) — Linux-специфичный
подход, который напрямую не переносится на macOS NE (нет настоящего
интерфейса с именем, который можно было бы так прочитать). Сделано
по-разному на двух платформах, с одинаковым контрактом наружу:

- **Linux** (`engine/linux.rs::get_traffic_totals`) — тот же
  `/proc/net/dev` на `tun-vroxory`, без изменений в подходе, просто
  перенесено из Python в Rust.
- **macOS** (`netunnel.go::TunnelHandle.{tx,rx}Bytes` + `GetStats()` →
  `PacketTunnelProvider.swift::handleAppMessage` → `engine/macos.rs::
  get_traffic_totals` через `NETunnelProviderSession.sendProviderMessage`) —
  счётчики живут в Go, на границе `WritePacket`/`ReadPacket`
  (единственная точка, через которую проходит вообще весь трафик
  тоннеля в обе стороны, независимо от TCP/UDP — тот же принцип, что у
  /proc/net/dev: считать на границе интерфейса, не на отдельных
  соединениях). Rust опрашивает по запросу (раз в секунду, инициатива
  на стороне фронтенда), а не получает push-уведомления — `.appex` не
  имеет собственного таймера для этого.

Оба пути отдают только суммарные байты с начала тоннеля (не
скорость) — дельту/скорость считает сам фронтенд (`App.tsx`) между
двумя последовательными опросами `get_traffic_totals`, как и в
Python-версии (там дельту считал поток `TrafficStats._run`, здесь —
React-эффект с `setInterval`).

### Индикатор памяти тоннеля (бюджет ~50МБ, ориентир Apple для NE на iOS)

Та же IPC-цепочка, что у статистики трафика выше (`PacketTunnelProvider.
swift::handleAppMessage` → `sendProviderMessage`), просто дополнительное
поле `rssBytes` в том же JSON-ответе. Считается на стороне Swift через
`mach_task_basic_info`/`task_info(MACH_TASK_BASIC_INFO)` — RSS ВСЕГО
процесса `.appex` (Swift runtime + NetworkExtension.framework + весь Go
внутри, не только Go-куча — именно так Apple считает лимит на iOS, и
именно так нужно сравнивать с бюджетом). На Linux аналог — RSS
root-процесса `vroxcore` через `/proc/<pid>/status` (новая команда
`mem-usage` в `privileged_helper.sh`, тот же паттерн, что у остальных
привилегированных операций — непривилегированный Rust-процесс не может
прочитать чужой `/proc` напрямую). Карточка в UI видна всегда, не
только при подключении (явный запрос — следить за бюджетом независимо
от состояния VPN).

### Пинг серверов на macOS — `-W` означает разное на Linux и BSD ping

`ping.rs` был портирован с Linux: `-W <секунды>` — таймаут ожидания
ответа. На macOS (BSD `ping`) `-W` — то же самое, но в **миллисекундах**
(см. `man ping`). `-W 3` на macOS означало «жди ответ 3мс» — гарантированный
провал для любого реального хоста, отсюда прочерки в UI у всех
пользователей macOS. Исправлено через `#[cfg(target_os = "macos")]` на
флаг `-t` (таймаут в секундах, тот же смысл, что у Linux `-W`). Заодно
добавлена прозрачная диагностика: `PingResult` теперь несёт текст
реальной причины провала (раньше любая ошибка — DNS, permission denied,
настоящий таймаут — выглядела одинаково голым прочерком); по тапу на
прочерк в UI текст показывается тостом.

### macOS: переход с прямого .dmg на TestFlight

Прямое распространение (Developer ID + notarization + .dmg,
описанное в разделах выше) было первым рабочим путём и оставалось
основным до этого момента. Решено перейти на **TestFlight** (внутреннее
тестирование через App Store Connect, не публичный App Store) — даёт
полноценный канал обновлений силами самого Apple вместо
самодельного: пробовали поднять `tauri-plugin-updater` для прямого
.dmg-пути (signing keypair, `latest.json`-манифест, .tar.gz-артефакт),
довели до рабочего прототипа, но решили не поддерживать собственную
PKI/хостинг обновлений параллельно с TestFlight — избыточно. Код этого
прототипа убран целиком (как и sidecar-путь раньше — два параллельных
механизма доставки одной платформе не имеет смысла поддерживать).

**Что реально меняется при переходе на App Store-подобную дистрибуцию:**

1. **App Sandbox обязателен** на главном приложении (`com.apple.security.
   app-sandbox` + `com.apple.security.network.client` в
   `macos/entitlements.plist`) — при прямом .dmg-распространении
   (Developer ID) сандбокс был не нужен вообще.
2. **`vroxcore` (Linux-sidecar бинарник) убран из macOS-бандла** —
   `tauri.macos.conf.json` (платформенный оверрайд, который Tauri сам
   подхватывает по суффиксу имени файла) переопределяет
   `bundle.externalBin` на пустой список только для macOS. Он давно не
   используется на macOS (NetworkExtension), но раньше продолжал
   попадать в бандл и проваливал sandbox-валидацию App Store Connect
   (`vroxcore` не подписан с `app-sandbox` entitlement — не нужен ему,
   это Linux-бинарник, но Apple проверяет ВСЕ исполняемые файлы внутри
   `.app`).
3. **Подпись — Apple Distribution, не Apple Development.** Нужны: новый
   сертификат `Apple Distribution` (Xcode → Settings → Accounts →
   Manage Certificates), отдельный `3rd Party Mac Developer Installer`
   (для подписи `.pkg` — создаётся только через ручной CSR-flow:
   Keychain Access → Certificate Assistant → Request a Certificate From
   a Certificate Authority → загрузить `.certSigningRequest` на
   developer.apple.com → Certificates → "+" → Mac Installer
   Distribution), и два provisioning-профиля типа **"Mac App Store
   Connect"** (не "Development"!) — по одному на `com.vroxory.vpn` и
   `com.vroxory.vpn.tunnel`. `macos-ext/VroxVPNNetworkExtension.xcodeproj`
   — Release-конфигурация обоих таргетов переведена на `CODE_SIGN_STYLE
   = Manual` с явным `PROVISIONING_PROFILE_SPECIFIER` (раньше
   `Automatic` — для обычного `build` action это означало "Development",
   не "Distribution", несмотря на имя конфигурации Release; Xcode
   переключается на Distribution автоматически только для `archive`
   action, который мы не используем — собираем через `xcodebuild ...
   build`, не `archive`).
4. **Недостающие метаданные**, на которые жалуется валидатор App Store
   Connect и которых не было нужно для .dmg: `CFBundleDisplayName` в
   Info.plist расширения, `LSApplicationCategoryType` у главного
   приложения (`bundle.category` в `tauri.conf.json`, Tauri сам
   проставляет нужный UTI).
5. **Загрузка `.pkg` в App Store Connect без `xcrun altool`/app-specific
   password** — рабочий трюк: вручную собрать валидный `.xcarchive`
   (`Info.plist` с `ApplicationProperties`/`SigningIdentity`/`Team` +
   `Products/Applications/<app>.app`) и положить в
   `~/Library/Developer/Xcode/Archives/<дата>/`. Xcode Organizer
   сканирует эту папку по структуре, не по тому, кто архив создал —
   подходит для любого внешнего тулчейна (тот же приём используют
   Flutter/React Native CI). Дальше обычный GUI-флоу: Organizer →
   Distribute App → **TestFlight Internal Only** (не "App Store
   Connect" — этот вариант ведёт к полному review, нам нужен только
   внутренний тест) → авторизация через уже залогиненный в Xcode Apple
   ID, без app-specific password.

`macos-ext/build-release.sh` (DMG) остался для быстрого локального
теста без полного TestFlight-цикла — `macos-ext/build-testflight.sh`
делает то же самое плюс Distribution-подпись и `.pkg`-упаковку.

## iOS: настоящее Tauri-приложение вместо SwiftUI-харнесса (июнь 2026)

Сначала считали, что у Tauri нет iOS-таргета, и добавили в `macos-ext/`
SwiftUI-хост `VroxVPNHost-iOS` (две кнопки, тестовый конфиг) — это
неверно: у Tauri v2 есть штатный `tauri ios init/build`. Настоящее
iOS-приложение — тот же React UI и тот же Rust, проект в
`app/src-tauri/gen/apple/`. Харнесс остался как артефакт спайка.

**Что понадобилось, чтобы собралось** (все грабли найдены прогоном
реальной сборки/экспорта/загрузки):

1. `tauri.ios.conf.json` с `externalBin: []` — Linux-sidecar не должен
   попадать в бандл (как `tauri.macos.conf.json`).
2. Трей и `tauri-plugin-single-instance` — desktop-only: `tray.rs`
   разбит на реальную desktop-реализацию и no-op-обёртки той же
   сигнатуры, плагин подключается под `cfg(desktop)`.
3. Все NE-развилки в Rust — `any(target_os = "macos", target_os = "ios")`:
   API `NETunnelProviderManager` одинаковый, модуль `engine::macos` один.
4. `gen/apple/project.yml`: таргет `VroxTunnelExtension` (тот же
   `PacketTunnelProvider.swift` + iOS-слайс `GoNetunnel.xcframework`),
   линковка `NetworkExtension.framework`, entitlement
   `com.apple.developer.networking.networkextension`. `tauri ios build`
   НЕ перегенерирует `.xcodeproj` — после правок `project.yml` нужен
   `xcodegen generate` внутри `gen/apple/`.
5. Ключи xcodegen `info:`/`entitlements:` генерируют файл с нуля и
   затирают `NSExtension`-блок и NE-entitlement — заменены на
   `INFOPLIST_FILE`/`CODE_SIGN_ENTITLEMENTS` (просто путь).
6. `Externals/` (там `libapp.a`) была в `sources:` без `buildPhase` —
   xcodegen копировал `.a` в `.app`, App Store Connect отклонял (90171).
   Фикс: `buildPhase: none`; `.ipa` 55МБ → 14МБ.
7. Подпись: Release — Manual + Apple Distribution + профили
   «vrox.vpn iOS App Store» / «vrox.vpn tunnel iOS App Store» (Automatic
   переключается на Distribution только при archive-action в Xcode).
   Debug — Automatic (добавлять тестовые устройства без ручных
   профилей).
8. `tauri ios build --export-method app-store-connect` генерирует
   ExportOptions с Automatic-подписью и игнорирует Manual-конфиг —
   падает на «requires a provisioning profile with the Network
   Extensions feature». Обход: собрать архив через `tauri ios build`, а
   экспортировать вручную: `xcodebuild -exportArchive` с
   `gen/apple/ExportOptionsManual.plist`. `tauri ios dev` сломан тем же
   образом — для итераций по кабелю есть `gen/apple/dev-install.sh`
   (debug-архив → экспорт с `ExportOptionsDev.plist` → `devicectl
   install/launch`).
9. App-иконки из `tauri icon` содержат альфа-канал — App Store Connect
   их отклоняет; альфа расплавлена на чёрный фон.
10. `excludeAPNs`/`excludeCellularServices` требуют iOS 16.4 / macOS
    13.3 — это свойства `NEVPNProtocol` (выставляются в
    `engine/macos/connect/mod.rs`), не `NEPacketTunnelNetworkSettings`.
    Deployment target поднят до 16.4 / 13.3.
11. `CFBundleVersion` расширения — `$(CURRENT_PROJECT_VERSION)`; дважды
    перезатирался хардкодом. Причина найдена позже: `tauri ios build
    --build-number` вызывает `agvtool new-version -all`, который
    переписывает версию во всех Info.plist и pbxproj.
    `build-testflight-ios.sh` бэкапит эти файлы и восстанавливает после
    сборки.
12. `macos-ext/build-testflight-ios.sh` изначально собирал SwiftUI-харнесс
    (тот же bundle id — App Store Connect принял бы заглушку вместо
    приложения). Переписан на Tauri: `tauri ios build --archive-only
    --build-number <git rev-list --count>` → `xcodebuild -exportArchive`
    с `ExportOptionsManual.plist` → проверка, что `CFBundleVersion`
    приложения и расширения совпадают.

NE не работает в iOS Simulator — тоннель проверяется только на
физическом устройстве.

## iOS: бюджет памяти NE-расширения (~50МБ) — что сделано

Главная проблема iOS — jetsam убивает расширение при превышении лимита
памяти. Метрика, по которой решает ОС, — `task_vm_info.phys_footprint`,
не `resident_size` (Go на Darwin отдаёт память через `MADV_FREE`, RSS
её ещё показывает). Индикатор в UI переведён на `phys_footprint`, а на
экран Stats выведена полная разбивка из `GetStats` (Go-куча, горутины,
число TCP/UDP relay, свободная память по `os_proc_available_memory`) —
без неё утечки ловились гаданием.

Что реально помогло, в порядке важности:

1. **`autoreleasepool` на каждую итерацию `pumpOutbound`.** Go-куча
   была 1.8МБ, relay — 0/0, а footprint рос до 50МБ: бесконечный цикл
   на dispatch-потоке без run loop копил autoreleased `Data`/`NSNumber`
   от каждого пакета в недренируемом пуле.
2. **Idle-таймаут на TCP relay** (раньше был только на UDP) — браузер
   держит keep-alive соединения после загрузки страницы; relay на них
   жили до конца сессии.
3. **Раздельные лимиты relay** (TCP/UDP) и idle timeout, настраиваемые
   из Settings. Дефолты Happ (300с/256/128) копили сотни соединений при
   листании Reels — kill за ~7 минут. Текущие дефолты 30с/64/32;
   `settings.rs::migrate()` обновляет у пользователей ровно-старые
   значения.
4. **Эвикшен самого старого соединения**, если
   `os_proc_available_memory() < 5МиБ` (первый cgo-вызов в `netunnel`;
   функция линкуется только на iOS — `memory_ios.go` + заглушка для
   macOS).
5. **Буферы:** `io.CopyBuffer` с пулом 4КБ вместо `io.Copy` 32КБ, пул
   для UDP-буфера, без лишней копии каждого входящего пакета, gVisor TCP
   buffer 256КБ → 64КБ, `GOMAXPROCS(1)`, `debug.SetMemoryLimit(30МиБ)`.
6. **QUIC receive windows** — окна растут под throughput и не сжимаются
   до конца соединения, а QUIC-соединение одно на весь тоннель. Прошли
   несколько итераций на живом тесте с видео; компромисс скорость/память
   зафиксирован в `netunnel.go`.
7. **Периодический QUIC-реконнект** (раз в 3 мин и при запасе < 15МБ) —
   сбрасывает накопленное состояние quic-go.

Системный трафик (push других приложений, LAN, сотовые сервисы) выведен
из тоннеля: `excludeAPNs`/`excludeLocalNetworks`/`excludeCellularServices`
+ `excludedRoutes` (раньше Rust их считал, а Swift не применял — висел
TODO).

## iOS: восстановление тоннеля после сна устройства

При блокировке экрана iOS замораживает расширение, UDP NAT-маппинг
истекает (~30–120с), QUIC-соединение умирает, и пользователь видел
«интернет пропал после блокировки» до ручного переподключения. Два
независимых механизма:

- `wake()` в `PacketTunnelProvider` — форсирует реконнект при
  пробуждении;
- `noteDialResult` в `netunnel` — 3 подряд неудачных дозвона
  `hyClient.TCP/UDP()` запускают реконнект сами (`wake()` не
  гарантирован для always-on VPN).

`maybeReconnect` дедуплицирует одновременные триггеры (forwarder-горутины,
тикеры, `wake`).

## Обновление ядра hysteria2: v2.9.2 → v2.12.3 (сентябрь 2026)

`packaging/hysteria2-patch/build.sh` → `UPSTREAM_TAG="app/v2.12.3"`. LTS-веток
у apernet/hysteria нет — берём последний стабильный `app/v*` тег.

- **Наш патч directDomains** (`direct-domains.patch` на `app/cmd/client.go`
  и `app/internal/tun/server.go`) лёг без конфликтов; `directmatch*`/
  `dnssniff_*` и `netunnel` компилируются без правок. Проверено: `go vet`
  `netunnel` + `internal/tun` (darwin и linux), `vroxcore` linux-amd64/
  arm64, `gomobile bind` ios+macos, `xcodebuild` расширения под macOS и iOS.
- **Убран пин `miekg/dns@v1.1.59`.** На v2.9.2 апстрим этот пакет не тянул;
  с v2.11 он сам зависит от v1.1.72 (обновлённый ACME-стек), и наш старый
  пин откатывал certmagic 0.25→0.21 и acmez.
- **Что даёт обновление клиенту:** маскировка QUIC-рукопожатия под Chrome
  (2.11, включена по умолчанию и в `vroxcore`, и в `netunnel` — поле
  `DisableChromeParrot` не выставляем), фикс паники BBR на малом MTU (2.12.0),
  quic-go 0.62. В 2.12.1 **сервер** шлёт QUIC stateless reset — клиент со
  «протухшим» соединением после сна переподключается сразу; работает, только
  когда сервер тоже ≥ 2.12.1, и дополняет наш `wake()`/`noteDialResult`.
- **Попутно найдено:** `gomobile bind` без `-macosversion` собирает Go-часть
  под версию macOS машины сборки (на macOS 27 — «built for newer macOS
  version (27.0) than being linked (13.3)»). `build-go-framework.sh` теперь
  явно передаёт `-macosversion 13.3 -iosversion 16.4` (= deployment targets).
- `bump.sh` падал на macOS: BSD sed не принимает голый `sed -i` — заменено
  на `sed -i.bak` + удаление бэкапа.

### Перегенерация iOS-проекта после перехода на Xcode 27

Закоммиченный `gen/apple/app.xcodeproj` разошёлся с `project.yml`: после
подъёма deploymentTarget до 16.4 `xcodegen generate` не запускали, и у
`app_iOS` осталось `IPHONEOS_DEPLOYMENT_TARGET = 14.0`. Старый Xcode это
терпел, Xcode 27 — нет («supported range is 15.0 to 27.0»). Проект
перегенерирован. Попутно: Automatic-подпись Debug (bb50f10) была сделана
правкой прямо в pbxproj и откатывалась при каждой регенерации —
перенесена в `project.yml`. Правило: **любые правки проекта — только в
`project.yml`, затем `xcodegen generate` внутри `gen/apple/`**.

### iOS-сборка на Xcode 27: временный патч swift-rs

Swift-часть Tauri (`tauri/mobile/ios-api`) собирается через `swift-rs`.
На Xcode 27 (Swift 6.4, SwiftPM по умолчанию на движке `swiftbuild`) это
ломалось дважды:

1. `swift-rs 1.0.7` передавал `-Xswiftc -sdk <iPhoneOS>`, а новый SwiftPM
   дописывал после них хостовые `-sdk MacOSX -target macos` — iOS-код
   компилировался против macOS SDK («UIKit not found»). Исправлено в
   `swift-rs 1.0.8` (`--triple`).
2. SwiftPM делает `@_cdecl`-экспорты статических библиотек локальными.
   1.0.8 возвращает им глобальность через `llvm-objcopy` (нужен
   `rustup component add llvm-tools`), но только в объекте самого пакета,
   не в общем шиме `SwiftRs.o` — линковка `libapp_lib.dylib` падала на
   `_retain_object`/`_release_object`/`_string_from_bytes`
   ([swift-rs#81](https://github.com/Brendonovich/swift-rs/issues/81)).
   Временно: `[patch.crates-io]` в `Cargo.toml` на коммит из PR #82,
   **убрать, когда фикс выйдет в релизе swift-rs**.

## macOS: iOS-механизмы экономии памяти рвали соединения

Симптом: на Mac через VPN приложение Claude бесконечно переподключалось,
в браузере сыпались `ERR_CONNECTION_CLOSED`. Причина — всё, что делалось
под ~50МБ jetsam iOS (разделы про память NE выше), работало и на macOS:

- `reconnectPeriodically` каждые 3 мин пересоздавал QUIC-клиент и
  эвиктил **все** relay-соединения — любое долгое соединение рвалось;
- relay-лимиты 30с простоя / 64 TCP / 32 UDP — браузер с вкладками
  упирался в 64, новые соединения получали RST; настройки этих лимитов
  в UI показываются только на iOS, на Mac их нельзя было поменять;
- `GOMAXPROCS(1)` и `SetMemoryLimit(30МиБ)` зря ограничивали Mac.

Исправлено: `isMemoryConstrained` (build-тег, `memory_ios.go` /
`memory_other.go`) включает runtime-тюнинг и фоновые механизмы только на
iOS; Rust на macOS передаёт `RelayLimits::MACOS` (300с / 2048 / 2048)
вместо значений из настроек. На iOS поведение не изменилось.

### macOS-сборка на Xcode 27: strip портит Mach-O

`strip` из Xcode 27 ломает Rust-бинарники: dyld отказывается их грузить
с «mis-aligned LINKEDIT string pool». Сначала падала компиляция
(proc-macro `foreign-types-macros` → «can't find crate», E0463), а после
обхода — оказался испорчен и сам `Contents/MacOS/app` (поймано
`xcrun dyld_info` до загрузки в TestFlight; такой .app упал бы при
запуске). Фикс: `app/src-tauri/.cargo/config.toml` — `-C strip=none`
только для `target_os = "macos"`. Linux стрипается как раньше, iOS
(staticlib) не затронут. Перед загрузкой macOS-сборки проверять
`xcrun dyld_info -platform <.app>/Contents/MacOS/app`.

### Поправка: iOS-сборка на Mac — режим памяти определяется во время работы

Исправление выше (build-тег `isMemoryConstrained` + `RelayLimits::MACOS`
под `target_os = "macos"`) не помогло на практике: на Mac ставится
**iOS-сборка из TestFlight** (Apple Silicon, `isiOSAppOnMac`,
`/Applications/vrox.vpn.app/Wrapper/…`). Она компилируется как iOS, так
что проверки при компиляции считали её iPhone, и iOS-механизмы продолжали
рвать соединения.

Теперь окружение определяет расширение во время работы:
`PacketTunnelProvider.swift::isMemoryConstrained` (`#if os(iOS)` +
`!ProcessInfo.isiOSAppOnMac`) добавляет в JSON-конфиг
`memoryConstrained`, Go (`netunnel.Config.MemoryConstrained`) по нему
включает или нет GOMAXPROCS/лимит кучи, фоновые механизмы и iOS-лимиты
relay (иначе — 300с / 2048 / 2048). Нет поля → ограниченный режим
(безопасно для iPhone). Rust снова всегда отдаёт лимиты из настроек —
они применяются только на настоящем iPhone/iPad.

## Отдельная macOS-сборка убрана — на Mac ставится iOS-сборка

Фактически на Mac уже работала iOS-сборка из TestFlight (Apple Silicon,
«Designed for iPad»), а нативная macOS-сборка была вторым продуктом с
собственным конвейером: xcodegen-проект в `macos-ext/`, встраивание
`.appex` в Tauri `.app` с переподписью, `.pkg`, отдельные профили,
обходы `strip` из Xcode 27. Решено держать один продукт.

Удалено: `macos-ext/` (macOS-таргеты, SwiftUI/AppKit тест-харнессы
`VroxVPNHost*`, `project.yml`, `build-release.sh`, `build-testflight.sh`,
`embed-into-tauri-app.sh`), `tauri.macos.conf.json`,
`app/src-tauri/macos/entitlements.plist`, `bundle.macOS` в
`tauri.conf.json`, `.cargo/config.toml` (обход strip был нужен только
macOS-бинарнику). Go-фреймворк собирается только с ios-слайсом.

Переехало в `ios/`: `TunnelExtension/` (`PacketTunnelProvider.swift`,
`Info.plist`, entitlements), `build-go-framework.sh`,
`build-testflight.sh` (бывший `build-testflight-ios.sh`), выход
`Frameworks/`. Пути в `gen/apple/project.yml` обновлены, проект
перегенерирован.

Оставлено сознательно: `engine::macos` и `#[cfg(any(macos, ios))]` в
Rust — модуль общий с iOS, а macOS-ветка cfg позволяет `cargo check` на
Mac без `--target`; `memory_other.go` — заглушка для `go vet` на
darwin-хосте. Старые macOS-сборки в App Store Connect нужно истечь
вручную (TestFlight → macOS → Expire), иначе TestFlight на Mac может
предлагать их вместо iOS-сборки.

## Настройка Performance убрана

Idle timeout / Max TCP / Max UDP в Settings (только iOS) убраны вместе со
всей цепочкой: `settings.json` → `RelayLimits` (Rust) → поля
`idleTimeoutSeconds`/`maxTcpConnections`/`maxUdpConnections` в
`netunnel.Config`. Значения подобраны на устройстве, крутить их руками
смысла нет, а на Mac они вообще не действовали. Единственный источник
лимитов — `netunnel/handler.go::applyRelayLimits` (iPhone: 30с / 64 / 32,
без jetsam: 300с / 2048 / 2048). `settings.rs::migrate()` (переводил
старые дефолты Happ на новые) удалён за ненадобностью; старые ключи в
`settings.json` у пользователей просто игнорируются.

## История трафика по дням (экран Stats)

Раньше бар-чарт на Stats был декоративным (синусоида), реальной истории
не было — счётчики тоннеля живут только в пределах сессии. Требование:
показывать **точно**, сколько трафика прошло, по дням за месяц.

Поэтому пишет не приложение (на iOS оно не работает в фоне и пропускало
бы трафик, пока свёрнуто), а тот, кто видит каждый байт:

- **iOS/iPadOS/Mac** — Go в расширении (`netunnel/history.go`): раз в 5с,
  при `sleep()` устройства (`FlushHistory` из Swift) и при `Stop()`
  прибавляет дельту `txBytes`/`rxBytes` к текущему локальному дню в
  `traffic_history.json` в App Group `group.com.vroxory.vpn` (путь передаёт
  Swift полем `historyPath`). Потерять можно только хвост ≤5с, если iOS
  убьёт процесс без `Stop()`.
- **Linux** — Rust (`traffic_history/recorder.rs`): приложение живёт в
  трее всё время подключения, раз в 5с и перед отключением прибавляет
  дельту счётчиков `tun-vroxory`.

Формат общий: массив `{date, upload, download}` по возрастанию даты,
ровно 30 дней (по столбику на день), запись через tmp + rename. Rust
читает (`get_traffic_history`), фронтенд строит окно 30 дней с нулями
для пустых дней (`utils/traffic-history.ts`). На графике: зажать и вести
— выбранный день с разбивкой ↑/↓, отпустить — сумма за месяц.

App Group требует capability в Apple Developer на обоих App ID и
перевыпуска App Store-профилей — без этого подпись Release не пройдёт.

## iOS 27: обязательный жизненный цикл UIScene

Сборка 4.0.0.124 падала на iPhone (iOS 27) сразу при запуске —
`EXC_BREAKPOINT` в `_UIApplicationEvaluateRuntimeIssueForNoSceneLifecycleAdoption`:
приложения, собранные с SDK iOS 27 (Xcode 27), обязаны использовать
UIScene, иначе UIKit останавливает процесс. На Mac (iOS-сборка через
`isiOSAppOnMac`) та же сборка работала — проверка там не срабатывает.

`tao` включает сцены по наличию `UIApplicationSceneManifest` в
Info.plist. На `tao 0.35` (Tauri 2.11) одного манифеста мало: release-
сборка падает из-за tao#1245 (см. tao#1340). Поэтому:
- Tauri 2.11 → 2.12 (`tao 0.37`, `wry 0.57`, плагины и JS-пакеты — на
  совместимые версии);
- в `gen/apple/project.yml` → `info.properties` добавлен
  `UIApplicationSceneManifest` с `UIApplicationSupportsMultipleScenes:
  false` (делегат сцены `tao` отдаёт сам через
  `configurationForConnectingSceneSession`).

## DNS тоннеля: DNS-over-HTTPS вместо UDP-DNS

Было: `NEDNSSettings(servers: ["1.1.1.1", "8.8.8.8"])` — обычный DNS
через тоннель. Каждый запрос — отдельный UDP-relay в `netunnel`, живущий
до idle timeout, а на iPhone их не больше 32 — при активном сёрфинге DNS
забивал лимит, новые запросы отбрасывались. Участок «VPN-сервер →
резолвер» шёл открытым текстом.

Стало: `NEDNSOverHTTPSSettings` (Cloudflare, `https://cloudflare-dns.com/
dns-query`, bootstrap-IP 1.1.1.1 / 1.0.0.1) — DoH делает сама iOS, одним
переиспользуемым TCP-соединением через тоннель; памяти расширения это не
стоит. DNSCrypt рассматривался и отклонён: отдельный `dnscrypt-proxy` в
расширении — лишние мегабайты под 50-МБ лимит iPhone при той же пользе.

## WireGuard / AmneziaWG рядом с hysteria2 (iOS)

Цель: подключаться к серверам wg-easy (обычный WireGuard) и, когда сервер
переведут на AmneziaWG, — к нему же, без переделки приложения.

- **Go** (`netunnel`): `amneziawg-go` (форк wireguard-go с маскировкой) —
  без параметров `Jc/S1…/H1…/I1…` это обычный WireGuard. Пакеты ходят через
  виртуальный TUN на каналах (`wg_tun.go`), как у hysteria2, но без gVisor
  и relay-соединений: WireGuard шифрует IP-пакеты целиком, памяти нужно
  меньше (Go-куча ~2 МБ в живом тесте). Общий интерфейс `Tunnel` +
  `Start(configJSON)` выбирает протокол по полю `protocol`; Swift работает
  с любым тоннелем через один Obj-C протокол (`NetunnelTunnelProtocol`).
  Счётчики, история трафика, режим памяти — общие.
- **Rust** (`wireguard/`): разбор wg-quick `.conf` (ровно один `[Peer]`,
  нужен IPv4 `Address`), хранение исходного текста в `wireguard.json` в
  папке данных приложения (решено не использовать Keychain на старте),
  JSON для расширения с Endpoint, уже разрезолвленным в IP. WireGuard-узел
  — обычный `Server` с полем `wireguard`, поэтому выбор, пинг, трей и
  исключение IP сервера из тоннеля не менялись.
- **Импорт**: шторка «+» → вкладка WireGuard — вставка текста, файл
  (`tauri-plugin-dialog`, файл копируется в песочницу, читает Rust) или QR
  (`tauri-plugin-barcode-scanner`, режим `windowed`: камера под прозрачной
  страницей, рамка и «Отмена» — наши, `html.is-scanning`). Оба плагина и
  capability `mobile.json` — только iOS; строка `NSCameraUsageDescription`
  в `gen/apple/project.yml`.
- **Linux** — не поддерживается (понятная ошибка при подключении, вкладки
  нет); отдельный этап.

Проверено вживую на wg-easy до сборки приложения: `.conf` → Rust JSON →
`netunnel` → рукопожатие и DNS-ответ через тоннель (тесты по env —
`wireguard_live_test.go`, `wireguard/provider.rs`; конфиг с ключами в
репозиторий не кладётся).

## Nodes: группы — источники, протокол — свойство узла

После появления WireGuard экран Nodes смешивал две логики: подписки
группировались по источнику, а WireGuard — по протоколу (отдельная группа
«WireGuard»). Единое правило теперь такое:

- **Группа = откуда сервер.** Подписка (группа на каждую, обновление ↻ и
  меню на всю группу) или «Added manually» (узлы, добавленные по одному,
  меню у каждого). Если подписка начнёт отдавать WireGuard, он попадёт в
  группу подписки без переделок.
- **Протокол = свойство узла:** метка в строке (Hysteria2 / WireGuard /
  AmneziaWG — WireGuard с параметрами маскировки) и фильтр-чипы
  All · Fastest · Hysteria2 · WireGuard.
- **«+» спрашивает источник, а не протокол:** вкладки Subscription /
  Server. В Server — ссылка `hysteria2://` или `.conf` (вставка, файл,
  QR), протокол определяется сам. PASTE в шапке так же различает ссылку
  на подписку и один сервер.

Технически: хранилище `wireguard/store.rs` стало `manual/`
(`manual_servers.json`, исходный текст узла; старый `wireguard.json`
читается, пока новый не создан), `Server.manual_id` вместо
`WireGuardProfile.id`. Одиночную hysteria2-ссылку раньше добавить было
нельзя — теперь можно. WireGuard на Linux в «Added manually» не
добавляется (понятная ошибка), hysteria2-ссылки — добавляются.


## Шлюз vroxgw и общий крейт vrox-core

Задача: завернуть часть домашней сети в VPN, когда роутер (MikroTik)
hysteria2 не умеет. Решение — шлюз на Linux-машине в LAN (VM на Synology,
`192.168.1.2`): роутер отправляет на неё трафик выбранных клиентов, она
пропускает его через тоннель. Инструкция по установке и памятка для
администратора роутера — `docs/GATEWAY.md`.

**Почему свой демон, а не скрипт с ванильным hysteria2.** Подписка,
YAML-конфиг, RU-обход (geoip + directDomains нашего форка) и пинг уже
написаны и отлажены в приложении; скрипт был бы второй реализацией той же
логики, которая со временем разошлась бы с первой, а обход по доменам
без нашего форка невозможен вовсе.

**vrox-core** (`crates/vrox-core`) — то, что общее у приложения и шлюза,
без Tauri: `subscription` (`Server`, загрузка, разбор `hysteria2://`),
`wireguard` (типы узла и `.conf`), `config_gen` (YAML целиком,
`base_excluded_routes`), `bypass` (geoip/geosite: чтение и обновление),
`ping`. Зависимость от Tauri в этих модулях была только через `AppHandle`
для путей — теперь пути передаются явно (`BypassDirs`), а приложение
вычисляет их в `bypass.rs`. В приложении остались способ запуска и
NE-специфика: `config_gen/linux.rs` (запись файла в `/tmp/vroxory-vpn`),
`config_gen/ne.rs` (JSON и `excludedRoutes`), `wireguard/provider.rs`.
Крейты без общего workspace: приложение подключает ядро по пути, свой
`Cargo.lock` и `target/` у `src-tauri` не меняются.

**vroxgw** (`crates/vroxgw`, `.deb` — `packaging/vroxgw/build-deb.sh`):
systemd-сервис, конфиг `/etc/vroxgw/config.toml`. Цикл: подписка (с кешем
на диске — шлюз поднимается и при недоступном сервере подписки) → узлы по
пингу (закреплённый `vroxgw switch` — первым, только что упавший —
последним) → первый, через который прошёл запрос, → наблюдение: процесс
vroxcore, проверка связи раз в 30 с (3 провала — узел мёртв), подписка и
RU-списки по таймеру без переподключения, пока узел не изменился.
Решения, которые не очевидны из кода:

- **Проверка связи привязана к TUN** (`reqwest … .interface`, то есть
  SO_BINDTODEVICE). Без привязки, пока hysteria2 ещё не поставил маршруты,
  запрос уходил бы напрямую через LAN и «успешно» проходил при мёртвом
  тоннеле.
- **Kill switch = `net.ipv4.ip_forward`**, а не drop-правила: форвардинг
  включается, только когда тоннель пропустил трафик. Правило «из LAN —
  только в tun» сломало бы RU-обход: исключённые маршруты и directDomains
  законно уводят часть трафика клиентов мимо тоннеля.
- **NAT на весь уходящий из LAN трафик**, не только в тоннель: обходящий
  тоннель пакет клиента уходит обратно на роутер, и без маскарадинга ответ
  шёл бы клиенту напрямую от роутера — асимметричный маршрут, на котором
  conntrack роутера помечает соединения invalid.
- **vroxgw — статический musl-бинарник** (сборка в Docker `rust:alpine`):
  не зависит от версии glibc на VM.

Не проверено вживую: транзитный (не локальный) трафик через sing-tun
auto_route и работа DNS-сниффера directDomains для клиентов LAN — до
сих пор оба пути проверялись только на трафике самой машины.

## Скорость: без bandwidth, QUIC-окна по режиму памяти

Симптом: 60–70 Мбит/с против 250–300 у Happ на той же подписке — на
Linux, шлюзе и iOS. Причина — `bandwidth` в конфиге клиента (100 mbps в
YAML, 25/100 в NE-JSON). Заявленный клиентом Rx сервер hysteria2 берёт
как скорость отдачи и включает Brutal вместо своего congestion control
(`core/server/server.go`, handshake) — цифра становится потолком.

- **bandwidth не передаём нигде** (`vrox-core/config_gen/yaml.rs`,
  `config_gen/ne.rs`), сервер работает на BBR, как с Happ. Лимит 25 mbps
  на iOS ставили против jetsam, но память на приём держат QUIC receive
  windows: сервер не может иметь в полёте больше окна при любом CC.
- **QUIC-окна — по `MemoryConstrained`** (`netunnel/quic_flow_control.go`):
  iPhone — прежние 64К/512К stream, 256К/2М connection; Mac (iOS-сборка
  без jetsam) — дефолты hysteria2 8М/20М. Раньше iPhone-окна действовали
  и на Mac, что резало один поток до ~80 Мбит/с при RTT 50 мс.
  Файл нельзя называть `quic_windows.go` — суффикс `_windows` Go считает
  build-констрейнтом GOOS=windows и молча пропускает файл.

Не проверено вживую: скорость после фикса и пик памяти расширения на
iPhone под BBR (Stats → память) при спидтесте и видео.

## Linux: UDP-буферы и BPF-фильтр DNS-сниффера

После снятия bandwidth (раздел выше) шлюз vroxgw разгонялся до 250–350
Мбит/с и обваливался до 10–70. Две независимые причины, обе общие с
Linux-приложением:

- **UDP-буферы ядра.** Дефолт Ubuntu `rmem_max` = 208 КБ, quic-go просит
  ~7 МБ. На высокой скорости буфер сокета переполнялся, ядро роняло
  пакеты, BBR сервера видел потери и сбрасывал скорость. Оба .deb теперь
  кладут `/etc/sysctl.d/60-vrox*.conf` с 7.5 МБ (рекомендация quic-go).
- **DNS-сниффер без фильтра** (`hysteria2-patch/dnssniff_linux.go`).
  Сырой `AF_PACKET`-сокет на основном интерфейсе получал КАЖДЫЙ пакет —
  копия и syscall на пакет, — хотя нужны только DNS-ответы. На шлюзе
  трафик LAN пересекает ens3 дважды, так что vroxcore разбирал в
  userspace весь тоннель: 197% CPU на 3 vCPU при загрузке 26 Мбит/с.
  Лечение — классический BPF в ядре (`dnssniff_bpf_linux.go`,
  `ip and udp src port 53`), проверен в bpf.VM и на реальном сокете в
  Linux-контейнере. Не повесился фильтр — сниффер не запускается
  (пропадает только доменный обход, geoip остаётся).

Итог на VM с 3 vCPU: загрузка стабильная ~350 Мбит/с, vroxcore ~220% CPU —
это уже стоимость самого трафика. Отсюда требование к VM в
`docs/GATEWAY.md`: от 2 vCPU.

## Кеш узлов подписок

После запуска экран Nodes был пуст, пока не вернётся загрузка подписки,
а без сети — пуст совсем. Причина: кеша не было вообще — в
`settings.json` лежат только `{url, name}` подписок, узлы жили лишь в
памяти фронтенда. Теперь команда `fetch_subscription`
(`app/src-tauri/src/subscription_cache.rs`) после удачной загрузки пишет
ответ в `subscription_cache.json` (url → узлы, userinfo, время) в папке
данных приложения, рядом с `settings.json` и `manual_servers.json`.
`useSubscriptions.loadFromMetas` сначала показывает кеш, обновление идёт
в фоне и тихо подменяет список; ошибка загрузки кеш не трогает. Удаление
подписки стирает её запись (там пароли узлов). Последний выбранный узел
берётся из кеша, поэтому `toggleConnection` перед подключением ищет его
свежую версию по имени. Шлюз `vroxgw` кешировал подписку и раньше
(`/var/lib/vroxgw/servers.json`) — там без изменений.

## AmneziaWG из 3x-ui: ссылки vpn:// и новые параметры

Подключение AmneziaWG, созданное в 3x-ui, не добавлялось ни вручную, ни
из подписки. Причин было три, все на нашей стороне:

- **Формат ссылки.** 3x-ui отдаёт клиента ссылкой `vpn://` — это base64
  от обычного `.conf`. Ручной импорт понимал только `hysteria2://` и
  текст с `[Interface]`, подписка оставляла только строки
  `hysteria2://`. Теперь `vrox-core/src/wireguard/vpn_link.rs`
  раскодирует ссылку и строит узел тем же `parse_conf`; имя узла — первый
  комментарий конфига (3x-ui пишет туда имя клиента). Принимают ссылку
  ручной импорт (вставка, файл, QR) и подписка. Формат `vpn://` самого
  AmneziaVPN (сжатый JSON) не поддерживается — ошибка говорит об этом.
- **Новые параметры AmneziaWG.** Кроме `Jc…I5` 3x-ui пишет
  `HeaderProtectionKey`, диапазоны `ContentPaddingAddition`,
  `RekeyAfterTime`, `RekeyTimeout`, `RejectAfterTime`, `KeepaliveTimeout`,
  `MaxHandshakeAttempts` и флаги `RandomTrailers`/`DisableCookies`. Rust
  их молча выбрасывал. Наш amneziawg-go v3 их уже поддерживает — нужно
  было только передать: имена и значения для UAPI переводит
  `netunnel/wg_amnezia.go` (ключ base64 → hex, `on`/`off` → true/false).
- **Проверка.** Живой тест `wireguard_live_test.go` на сервере 3x-ui:
  только с `Jc…I1` рукопожатия нет (0 принятых байт), со всеми
  параметрами DNS-ответ через тоннель приходит за 2 с.

WireGuard по-прежнему только iOS/Android: на Linux узлы `vpn://` из
подписки отбрасываются (`subscription_cache.rs`), шлюз отбрасывал
WireGuard-узлы и раньше.

## Корпоративная сеть Texstor (тумблер)

Сотрудникам нужен доступ к базам и сервисам Docker на сервере Texstor и к
закрытым доменам — только через VPN. Сервисы живут в overlay-сети Swarm
`dokploy-network` (10.0.1.0/24); с хоста, где работает 3x-ui
(`network_mode: host`), этой сети не видно. Поэтому на сервере стоит
шлюз `corp-gateway` внутри `dokploy-network`: gost (SOCKS) и CoreDNS.
CoreDNS отвечает внутренними адресами на закрытые домены (внутренний
Traefik) и имена вида `db.texstor.corp`. Xray на inbound «Texstor Corp»
отправляет `10.0.1.0/24` в шлюз, а виртуальный адрес `10.8.0.53` — в
CoreDNS.

В приложении режим включается сам при подключении к узлу «Texstor Corp»
(`is_corp_node`), на всех платформах; адреса — константы в
`config_gen/corp.rs`:

- **Маршруты.** `base_excluded_routes` всегда пускает 10.0.0.0/8 мимо
  тоннеля, и запросы к сервисам до сервера не доходили. На этом узле
  `keep_in_tunnel` (общий для всех платформ, `vrox-core/config_gen`, им же
  пользуется WireGuard) убирает это исключение: на iOS/Android — в
  excludedRoutes, на Linux — в `tun.route.ipv4Exclude` YAML.
- **DNS** — по-разному, потому что разные ограничения:
  - iOS/macOS — DoH на `10.8.0.53` (URL с доменом сертификата CoreDNS):
    на iPhone не больше 32 UDP-relay, обычный UDP-DNS забивал лимит. Поля
    `dnsServers`/`dnsURL` кладёт Rust в конфиг, читает
    `PacketTunnelProvider.swift::makeDNSSettings`, Go их игнорирует;
  - Android — обычный DNS `10.8.0.53` через `StartArgs.dnsServers`
    (VpnService не умеет DoH, лимита на relay у процесса нет);
  - Linux — split DNS systemd-resolved на `tun-vroxory`: только
    корпоративные домены на `10.8.0.53` (команда `corp-dns` в
    privileged_helper.sh с фиксированными значениями), остальной DNS как
    раньше. Без resolvectl тоннель работает, не резолвятся только
    внутренние имена.

Первая версия включала режим ручным тумблером в настройках на любом узле:
на NL/DE с ним пропадал DNS — `10.8.0.53` есть только за Texstor. Тумблер
убран, режим определяется узлом (адрес и порт Texstor Corp).

## IPv6 в тоннеле на iOS/macOS (NE)

Расширение не задавало `ipv6Settings`, хотя Rust присылал `inet6Addr`
(в configJSON) и `ipv6Exclude`, а gVisor-стек netunnel IPv6 поднимал. В
сети с IPv6 весь IPv6-трафик шёл мимо VPN с реального (российского)
адреса. Теперь для hysteria2 (есть `inet6Addr`) IPv6 заворачивается в
тоннель целиком (`NEIPv6Route.default()` + `ipv6Exclude`), как на Android;
у WireGuard `inet6Addr` нет — IPv6 по-прежнему вне тоннеля.

Сопутствующее в netunnel: `DialError` от сервера (сервер жив, но сам не
дозвонился — например, у выхода нет IPv6) больше не считается признаком
мёртвого тоннеля и не копит streak для реконнекта. Браузер на RST сразу
откатывается на IPv4.

## Кеши сборки и системная авторизация на Linux

- Tauri переиспользует Vite-сборку по хешу исходников, зависимостей и параметров
  Vite. Android и iOS берут Go-компоненты из общего кеша подготовленного форка.
  Стандартная iOS-сборка использует arm64 для устройств и Apple Silicon Mac.
  Для симулятора задаётся `VROX_IOS_GO_TARGET=ios,iossimulator`.
- Linux собирает Go-sidecar для выбранной архитектуры. Сборка шлюза сохраняет
  Cargo-кеш и слой Docker с компилятором между упаковками .deb.
- Linux-помощник получает полномочия в системном диалоге Polkit при подключении.
  VPN, маршруты и правила Kill switch живут в пределах этой сессии. Закрытие
  канала управления запускает очистку. При обновлении .deb удаляется правило
  старой версии, которое позволяло выполнять помощник и vroxcore без пароля.
  Для установки .deb из клиента действует отдельная системная авторизация.
