#!/bin/bash
# pkexec применяет штатную аутентификацию Polkit. Управление сессией идёт
# по stdin: EOF (в том числе при падении UI) закрывает тоннель и правила.
set -euo pipefail
umask 077

TUN_IFACE=tun-vroxory
STATE_DIR=/run/vrox-vpn
WG_CONFIG="$STATE_DIR/$TUN_IFACE.conf"
KILLSWITCH_TABLE=vroxory_killswitch
TUNNEL_PID=
CONTROL_PID=
RP_FILTER_STATE="$STATE_DIR/rp_filter"
WG_DRIVER=

drop_routes() {
    nft delete table inet "$KILLSWITCH_TABLE" 2>/dev/null || true
    if command -v resolvconf >/dev/null 2>&1; then
        resolvconf -d "$TUN_IFACE" 2>/dev/null || true
    fi
    ip link delete dev "$TUN_IFACE" 2>/dev/null || true
}

stop_process() {
    local pid="$1"
    kill -TERM "$pid" 2>/dev/null || return 0
    for _ in {1..15}; do
        kill -0 "$pid" 2>/dev/null || return 0
        sleep 0.2
    done
    kill -KILL "$pid" 2>/dev/null || true
}

restore_rp_filter() {
    local original
    if [[ -r "$RP_FILTER_STATE" ]]; then
        original="$(< "$RP_FILTER_STATE")"
        if [[ "$original" =~ ^[01]$ ]] && [[ "$(sysctl -n net.ipv4.conf.all.rp_filter)" == 2 ]]; then
            sysctl -qw "net.ipv4.conf.all.rp_filter=$original" || return 1
        fi
        rm -f "$RP_FILTER_STATE"
    fi
}

cleanup() {
    local status=$?
    if [[ -n "$CONTROL_PID" ]]; then
        kill "$CONTROL_PID" 2>/dev/null || true
    fi
    if [[ -n "$TUNNEL_PID" ]]; then
        stop_process "$TUNNEL_PID"
        wait "$TUNNEL_PID" 2>/dev/null || true
    fi
    if [[ -n "$WG_DRIVER" ]]; then
        "$WG_DRIVER" down "$WG_CONFIG" 2>/dev/null || true
    fi
    drop_routes
    restore_rp_filter || true
    rm -f "$WG_CONFIG"
    exit "$status"
}

prepare() {
    mkdir -m 700 -p "$STATE_DIR"
    exec 9>"$STATE_DIR/tunnel.lock"
    flock -n 9 || { echo "VroxVPN уже управляет тоннелем" >&2; exit 1; }
    trap cleanup EXIT
    trap 'exit 0' TERM
    trap 'exit 1' INT HUP
    (IFS= read -r -u 3 || true; kill -TERM "$$") &
    CONTROL_PID=$!
    # Оставшиеся после старой версии процессы запускались без менеджера сессии.
    local pid
    while IFS= read -r pid; do
        [[ -z "$pid" ]] || stop_process "$pid"
    done < <(pgrep -f '^(/[^ ]*/)?vroxcore(-[[:alnum:]_-]+)? client --config /tmp/vroxory-vpn/' || true)
    if [[ -f "$WG_CONFIG" ]]; then
        for driver in awg-quick wg-quick; do
            if command -v "$driver" >/dev/null 2>&1; then
                "$driver" down "$WG_CONFIG" 2>/dev/null || true
            fi
        done
        rm -f "$WG_CONFIG"
    fi
    drop_routes
    local rp_filter
    restore_rp_filter
    rp_filter="$(sysctl -n net.ipv4.conf.all.rp_filter)"
    if [[ "$rp_filter" != 2 ]]; then
        printf '%s\n' "$rp_filter" > "$RP_FILTER_STATE"
        sysctl -qw net.ipv4.conf.all.rp_filter=2
    fi
}

start_wireguard() {
    install -m 600 "$1" "$WG_CONFIG"
    if grep -qiE '^[[:space:]]*(PreUp|PostUp|PreDown|PostDown|SaveConfig)[[:space:]]*=' "$WG_CONFIG"; then
        echo "В профиле WireGuard запрещены системные хуки" >&2
        return 1
    fi
    if grep -qiE '^(Jc|Jmin|Jmax|S[1-4]|H[1-4]|I[1-5]) *=' "$WG_CONFIG"; then
        if command -v awg-quick >/dev/null 2>&1; then
            WG_DRIVER=awg-quick
        else
            sed -i -E '/^[JjSsHhIi][0-9a-zA-Z]* *=/d' "$WG_CONFIG"
        fi
    fi
    WG_DRIVER="${WG_DRIVER:-wg-quick}"
    "$WG_DRIVER" up "$WG_CONFIG"
}

apply_corporate_dns() {
    resolvectl dns "$TUN_IFACE" 10.8.0.53 &&
        resolvectl domain "$TUN_IFACE" '~texstor.com' '~crmtochka.com' '~vroxory.com' '~corp'
}

start_tunnel() {
    local config="$1" binary="$2" corporate="$3" nft_rules="$4"
    [[ "$config" =~ ^/tmp/vroxory-vpn/[a-zA-Z0-9_-]+\.(yaml|conf)$ && -f "$config" ]] ||
        { echo "Недопустимый путь конфига" >&2; return 1; }
    exec 3<&0
    prepare
    if [[ "$config" == *.conf ]]; then
        start_wireguard "$config"
    else
        "$binary" client --config "$config" </dev/null 3<&- 9>&- &
        TUNNEL_PID=$!
    fi
    for _ in {1..150}; do
        if ip link show dev "$TUN_IFACE" >/dev/null 2>&1; then break; fi
        if [[ -n "$TUNNEL_PID" ]] && ! kill -0 "$TUNNEL_PID" 2>/dev/null; then
            return 1
        fi
        sleep 0.2
    done
    ip link show dev "$TUN_IFACE" >/dev/null
    if [[ "$corporate" == yes ]]; then
        apply_corporate_dns || echo "Не удалось настроить корпоративный DNS" >&2
    fi
    if [[ -n "$nft_rules" ]]; then
        printf '%s\n' "$nft_rules" | nft -f -
    fi
    printf 'VROX_TUNNEL_READY %s\n' "${TUNNEL_PID:-0}"
    if [[ -n "$TUNNEL_PID" ]]; then
        wait "$TUNNEL_PID" || true
        TUNNEL_PID=
        if [[ -z "$nft_rules" ]]; then return 1; fi
        printf 'VROX_TUNNEL_PROTECTED\n'
    fi
    wait "$CONTROL_PID"
}

case "${1:-}" in
    start) start_tunnel "${2:?}" "${3-}" "${4:?}" "${5-}" ;;
    install-deb)
        [[ "${2-}" =~ ^/tmp/vroxory-vpn/[a-zA-Z0-9_-]+\.deb$ ]] || exit 1
        exec dpkg -i "$2"
        ;;
    *) echo "Неизвестная команда" >&2; exit 1 ;;
esac
