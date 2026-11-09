#!/bin/bash
# Единая точка входа для всех привилегированных операций vrox.vpn.
#
# Полный путь к этому файлу — единственное, что разрешено выполнять через
# pkexec без пароля (см. polkit-правило в packaging/deb/DEBIAN/postinst).
# Раньше правило разрешало pkexec для любых программ,
# чей путь содержал подстроки "/bin/sh", "/kill", "/ip", "/nft", "/sysctl",
# "/apt-get" — это давало passwordless root для произвольных команд любому
# процессу, запущенному пользователем из группы sudo. Теперь polkit матчит
# ТОЛЬКО точный путь к этому скрипту, а сам скрипт принимает только
# конкретные подкоманды с провалидированными аргументами — никакого
# произвольного выполнения команд через него быть не может.
set -euo pipefail

TUN_IFACE="tun-vroxory"
KILLSWITCH_TABLE="vroxory_killswitch"

cmd="${1:-}"
shift || true

case "$cmd" in
    loosen-rp-filter)
        # без этого ядро дропает ответы из TUN из-за строгого reverse-path filter
        sysctl -w net.ipv4.conf.all.rp_filter=2 net.ipv4.conf.default.rp_filter=2
        ;;

    kill-hysteria)
        # pkexec — не сам процесс hysteria2, а отдельный supervisor: сигнал,
        # отправленный pid-у, который видит Python (Popen.pid), убивает
        # только supervisor, а настоящий root-процесс hysteria2 остаётся
        # висеть и держит TUN-устройство захваченным. Поэтому ищем
        # настоящий процесс по уникальному пути конфига, а не по pid.
        signal="${1:?missing signal}"
        config="${2:?missing config path}"
        case "$signal" in
            TERM|KILL) ;;
            *) echo "недопустимый сигнал: $signal" >&2; exit 1 ;;
        esac
        case "$config" in
            /tmp/vroxory-vpn/*.yaml)
                pkill "-$signal" -f "vroxcore .*--config $config" || true
                ;;
            /tmp/vroxory-vpn/*.conf)
                conf_target="/tmp/vroxory-vpn/${TUN_IFACE}.conf"
                if command -v awg-quick >/dev/null 2>&1; then
                    awg-quick down "$conf_target" 2>/dev/null || true
                fi
                if command -v wg-quick >/dev/null 2>&1; then
                    wg-quick down "$conf_target" 2>/dev/null || true
                fi
                ip link delete dev "$TUN_IFACE" 2>/dev/null || true
                rm -f "$conf_target" 2>/dev/null || true
                ;;
            *) echo "недопустимый путь конфига: $config" >&2; exit 1 ;;
        esac
        ;;

    kill-all-hysteria)
        # вызывается при старте приложения — подчищает осиротевший
        # root-процесс vroxcore и WireGuard интерфейс, если прошлый запуск
        # приложения был убит/он крашнулся до disconnect
        pkill -TERM -f "vroxcore .*--config /tmp/vroxory-vpn/" || true
        conf_target="/tmp/vroxory-vpn/${TUN_IFACE}.conf"
        if command -v awg-quick >/dev/null 2>&1; then
            awg-quick down "$conf_target" 2>/dev/null || true
        fi
        if command -v wg-quick >/dev/null 2>&1; then
            wg-quick down "$conf_target" 2>/dev/null || true
        fi
        ip link delete dev "$TUN_IFACE" 2>/dev/null || true
        rm -f "$conf_target" 2>/dev/null || true
        ;;

    is-running)
        # опрос для kill_client: вместо фиксированной паузы ждём
        # фактического завершения процесса перед delete-tun
        config="${1:?missing config path}"
        case "$config" in
            /tmp/vroxory-vpn/*.yaml)
                pgrep -f "vroxcore .*--config $config" > /dev/null
                ;;
            /tmp/vroxory-vpn/*.conf)
                ip link show "$TUN_IFACE" > /dev/null 2>&1
                ;;
            *) echo "недопустимый путь конфига: $config" >&2; exit 1 ;;
        esac
        ;;

    wg-up)
        config="${1:?missing config path}"
        case "$config" in
            /tmp/vroxory-vpn/*.conf) ;;
            *) echo "недопустимый путь конфига: $config" >&2; exit 1 ;;
        esac

        conf_target="/tmp/vroxory-vpn/${TUN_IFACE}.conf"
        cp "$config" "$conf_target"
        chmod 600 "$conf_target"

        ip link delete dev "$TUN_IFACE" 2>/dev/null || true

        is_amnezia=false
        if grep -q -i -E '^(Jc|Jmin|Jmax|S1|S2|S3|S4|H1|H2|H3|H4|I1|I2|I3|I4|I5) *=' "$conf_target"; then
            is_amnezia=true
        fi

        if [ "$is_amnezia" = true ] && command -v awg-quick >/dev/null 2>&1; then
            awg-quick up "$conf_target"
        elif command -v wg-quick >/dev/null 2>&1; then
            if [ "$is_amnezia" = true ]; then
                sed -i -E '/^[JjSsHhIi][0-9a-zA-Z]* *=/d' "$conf_target"
            fi
            wg-quick up "$conf_target"
        elif command -v ip >/dev/null 2>&1 && command -v wg >/dev/null 2>&1; then
            ip link add dev "$TUN_IFACE" type wireguard
            addr=$(grep -E '^Address *=' "$conf_target" | head -1 | cut -d= -f2- | tr -d ' ')
            ip addr add "$addr" dev "$TUN_IFACE"
            wg setconf "$TUN_IFACE" "$conf_target"
            ip link set mtu 1280 up dev "$TUN_IFACE"
            ip route add 0.0.0.0/0 dev "$TUN_IFACE"
        else
            echo "wireguard-tools (wg-quick) не установлен в системе" >&2
            exit 1
        fi
        ;;

    wg-down)
        conf_target="/tmp/vroxory-vpn/${TUN_IFACE}.conf"
        if command -v awg-quick >/dev/null 2>&1; then
            awg-quick down "$conf_target" 2>/dev/null || true
        fi
        if command -v wg-quick >/dev/null 2>&1; then
            wg-quick down "$conf_target" 2>/dev/null || true
        fi
        ip link delete dev "$TUN_IFACE" 2>/dev/null || true
        rm -f "$conf_target" 2>/dev/null || true
        ;;

    install-deb)
        # Свой механизм автообновления (см. engine/linux.rs::
        # install_update) — штатный tauri-plugin-updater не умеет .deb.
        # sha256 уже проверен на стороне Rust до вызова сюда — здесь
        # только ограничение по пути (та же защита от произвольного
        # пути, что и у остальных команд этого скрипта).
        deb_path="${1:?missing deb path}"
        case "$deb_path" in
            /tmp/vroxory-vpn/*.deb) ;;
            *) echo "недопустимый путь .deb: $deb_path" >&2; exit 1 ;;
        esac
        dpkg -i "$deb_path"
        ;;

    mem-usage)
        # RSS root-процесса vroxcore в байтах, через /proc — наш
        # непривилегированный Rust-процесс не может прочитать
        # /proc/<pid>/status root-владельца напрямую (отсюда и весь этот
        # helper). Используется для индикатора памяти в UI (см.
        # docs/ARCHITECTURE.md) — на Linux нет жёсткого лимита Apple на
        # NE-расширения (это чисто macOS/iOS-ограничение), но цифра всё
        # равно полезна для сравнения с .appex-веткой.
        config="${1:?missing config path}"
        case "$config" in
            /tmp/vroxory-vpn/*.yaml)
                pid="$(pgrep -f "vroxcore .*--config $config" | head -1)"
                if [[ -z "$pid" ]]; then
                    echo "0"
                    exit 0
                fi
                awk '/^VmRSS:/ { print $2 * 1024; exit }' "/proc/$pid/status"
                ;;
            /tmp/vroxory-vpn/*.conf)
                echo "0"
                ;;
            *) echo "недопустимый путь конфига: $config" >&2; exit 1 ;;
        esac
        ;;

    delete-tun)
        iface="${1:?missing interface}"
        if [[ "$iface" != "$TUN_IFACE" ]]; then
            echo "недопустимый интерфейс: $iface" >&2
            exit 1
        fi
        ip link delete "$iface"
        ;;

    corp-dns)
        # Корпоративная сеть Texstor (узел Texstor Corp): split DNS на
        # интерфейсе тоннеля — только корпоративные домены идут на
        # виртуальный DNS 10.8.0.53 (Xray → CoreDNS шлюза), остальное — как
        # раньше. Значения — константы, не аргументы (как и у остальных
        # команд); менять синхронно с app/src-tauri/src/config_gen/corp.rs.
        # Настройка живёт на самом интерфейсе и пропадает вместе с ним при
        # отключении. Интерфейс создаёт vroxcore — ждём его до 5 секунд.
        for _ in $(seq 1 25); do
            ip link show "$TUN_IFACE" >/dev/null 2>&1 && break
            sleep 0.2
        done
        command -v resolvectl >/dev/null || { echo "нет resolvectl (systemd-resolved)" >&2; exit 1; }
        resolvectl dns "$TUN_IFACE" 10.8.0.53
        resolvectl domain "$TUN_IFACE" '~texstor.com' '~crmtochka.com' '~vroxory.com' '~corp'
        ;;

    nft-apply)
        # правила читаются из stdin — формирует их наш Python-код
        nft -f -
        ;;

    nft-delete-table)
        table="${1:?missing table}"
        if [[ "$table" != "$KILLSWITCH_TABLE" ]]; then
            echo "недопустимая таблица: $table" >&2
            exit 1
        fi
        nft delete table inet "$table"
        ;;

    install-polkit-rule)
        # Разрешает passwordless pkexec для ЭТОГО helper-скрипта и для
        # vroxcore — без этого Rust-приложение спрашивало бы пароль на
        # каждый отдельный pkexec-вызов (3 раза на connect, 2 на disconnect).
        # Пути фиксированные константы, а не аргумент — иначе вызывающий
        # (ещё не root) мог бы попросить разрешить passwordless root для
        # произвольного пути.
        mkdir -p /etc/polkit-1/rules.d
        cat > /etc/polkit-1/rules.d/49-vrox-vpn-tauri.rules << 'POLKIT'
polkit.addRule(function(action, subject) {
    if (action.id != "org.freedesktop.policykit.exec") {
        return;
    }
    if (!subject.isInGroup("sudo")) {
        return;
    }
    var allowed = [
        "/usr/lib/vrox.vpn/resources/privileged_helper.sh",
        "/usr/bin/vroxcore"
    ];
    if (allowed.indexOf(action.lookup("program")) !== -1) {
        return polkit.Result.YES;
    }
});
POLKIT
        ;;

    *)
        echo "неизвестная команда: $cmd" >&2
        exit 1
        ;;
esac
