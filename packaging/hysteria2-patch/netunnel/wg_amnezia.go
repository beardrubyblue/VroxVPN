package netunnel

import (
	"fmt"
	"strings"
)

// amneziaParams — параметры AmneziaWG: имя в .conf (Rust приводит к
// строчным, без подчёркиваний) → имя в UAPI amneziawg-go v3
// (device/uapi.go). Без них клиент работает как обычный WireGuard (wg-easy).
//
// Вторая половина (headerprotectionkey…disablecookies) — параметры новой
// AmneziaWG, которые выдаёт 3x-ui (inbound amneziawg, ссылка vpn://).
// Раньше netunnel знал только Jc…I5, а Rust молча выбрасывал остальное:
// конфиг «импортировался», но рукопожатие с сервером, где включены
// защита заголовков и случайные хвосты, не проходило. Проверено живым
// тестом (wireguard_live_test.go) на сервере 3x-ui: только с Jc…I1 —
// handshakeAgeSec -1 и 0 принятых байт, со всеми параметрами — DNS-ответ
// через тоннель за 2 с.
var amneziaParams = map[string]string{
	"jc": "jc", "jmin": "jmin", "jmax": "jmax",
	"s1": "s1", "s2": "s2", "s3": "s3", "s4": "s4",
	"h1": "h1", "h2": "h2", "h3": "h3", "h4": "h4",
	"i1": "i1", "i2": "i2", "i3": "i3", "i4": "i4", "i5": "i5",
	"headerprotectionkey":    "header_protection_key",
	"contentpaddingaddition": "content_padding_addition",
	"rekeyaftertime":         "rekey_after_time",
	"rekeytimeout":           "rekey_timeout",
	"rejectaftertime":        "reject_after_time",
	"keepalivetimeout":       "keepalive_timeout",
	"maxhandshakeattempts":   "max_handshake_attempts",
	"randomtrailers":         "random_trailers",
	"disablecookies":         "disable_cookies",
}

// amneziaUAPIValue — значение из .conf в виде, который ждёт UAPI: ключ
// защиты заголовков — base64 → hex (как остальные ключи), флаги — `on`/
// `off` из .conf → true/false (UAPI разбирает их strconv.ParseBool).
// Диапазоны «23-43» UAPI принимает как есть.
func amneziaUAPIValue(param, value string) (string, error) {
	switch param {
	case "headerprotectionkey":
		return keyHex("header protection key", value)
	case "randomtrailers", "disablecookies":
		switch strings.ToLower(strings.TrimSpace(value)) {
		case "on", "true", "yes", "1":
			return "true", nil
		case "off", "false", "no", "0":
			return "false", nil
		}
		return "", fmt.Errorf("netunnel: wireguard: invalid %s %q", param, value)
	}
	return value, nil
}
