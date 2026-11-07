package netunnel

import (
	"io"
	"strings"
	"sync"
	"time"
)

// defaultDesyncDomains — домены, подвергающиеся замедлению/блокировке ТСПУ по SNI,
// для которых локальная десинхронизация (split-at-SNI) даёт прямой доступ
// без проксирования через VPS (Discord и сервисы без привязки IP к сессии).
// YouTube идёт через туннель: Google защищает потоки videoplayback криптографической
// привязкой IP (IP mismatch между metadata и media вызывает 403 Forbidden).
// Внутри туннеля Hysteria 2 / WireGuard трафик зашифрован и не замедляется ТСПУ.
var defaultDesyncDomains = []string{
	"discord.com",
	"discord.gg",
	"discordapp.com",
	"discordapp.net",
	"discord.media",
	"discordcdn.com",
}

// isDesyncTarget проверяет, совпадает ли SNI с целевыми доменами замедления.
func isDesyncTarget(sni string, customDomains []string) bool {
	sni = strings.ToLower(strings.TrimSuffix(strings.TrimSpace(sni), "."))
	if sni == "" {
		return false
	}
	// googleapis.com (включая youtubei.googleapis.com, oauth, play) — это API Google,
	// которые не блокируются в РФ и должны оставаться в туннеле. Распил SNI на googleapis
	// ломает хендшейк GFE и авторизацию.
	if strings.HasSuffix(sni, "googleapis.com") {
		return false
	}
	all := defaultDesyncDomains
	if len(customDomains) > 0 {
		all = append(all, customDomains...)
	}
	for _, target := range all {
		target = strings.ToLower(strings.TrimSuffix(strings.TrimSpace(target), "."))
		if sni == target || strings.HasSuffix(sni, "."+target) {
			return true
		}
	}
	return false
}

// findSplitPos вычисляет позицию разделения ClientHello внутри целевого домена (ByeDPI 0+sm / Zapret midsld).
// Если разделять прямо перед доменом (offset), второй пакет содержит полное имя домена ("googlevideo.com")
// в открытом виде, что триггерит сигнатурные правила ТСПУ.
// Разделение посреди ключевого слова (например, "google" и "video.com") гарантирует,
// что ни один из двух сегментов не содержит заблокированного слова целиком.
func findSplitPos(offset int, sni string) int {
	lower := strings.ToLower(sni)
	if idx := strings.Index(lower, "googlevideo"); idx != -1 {
		return offset + idx + 6 // "google" | "video"
	}
	if idx := strings.Index(lower, "youtube"); idx != -1 {
		return offset + idx + 3 // "you" | "tube"
	}
	if idx := strings.Index(lower, "discord"); idx != -1 {
		return offset + idx + 3 // "dis" | "cord"
	}
	if len(sni) > 4 {
		return offset + len(sni)/2
	}
	return offset
}

// extractSNI извлекает SNI и смещение его строки из TLS ClientHello.
func extractSNI(data []byte) (sni string, offset int, ok bool) {
	// Минимальная длина ClientHello: 5 (заголовок записи) + 4 (хендшейк) + 2 (версия) + 32 (random) = 43 байта
	if len(data) < 43 || data[0] != 0x16 || data[1] != 0x03 {
		return "", 0, false
	}
	// Handshake Type == 0x01 (ClientHello)
	if data[5] != 0x01 {
		return "", 0, false
	}

	pos := 43
	if pos >= len(data) {
		return "", 0, false
	}

	// Session ID length
	sessLen := int(data[pos])
	pos += 1 + sessLen
	if pos+2 > len(data) {
		return "", 0, false
	}

	// Cipher Suites length
	cipherLen := int(data[pos])<<8 | int(data[pos+1])
	pos += 2 + cipherLen
	if pos+1 > len(data) {
		return "", 0, false
	}

	// Compression Methods length
	compLen := int(data[pos])
	pos += 1 + compLen
	if pos+2 > len(data) {
		return "", 0, false
	}

	// Extensions length
	extLen := int(data[pos])<<8 | int(data[pos+1])
	pos += 2
	extEnd := pos + extLen
	if extEnd > len(data) {
		extEnd = len(data)
	}

	// Обход расширений
	for pos+4 <= extEnd {
		extType := int(data[pos])<<8 | int(data[pos+1])
		extDataLen := int(data[pos+2])<<8 | int(data[pos+3])
		pos += 4

		if extType == 0 { // server_name extension
			if pos+2 > extEnd {
				return "", 0, false
			}
			listLen := int(data[pos])<<8 | int(data[pos+1])
			pos += 2
			listEnd := pos + listLen
			if listEnd > extEnd {
				listEnd = extEnd
			}
			for pos+3 <= listEnd {
				nameType := data[pos]
				nameLen := int(data[pos+1])<<8 | int(data[pos+2])
				pos += 3
				if nameType == 0 && pos+nameLen <= listEnd {
					nameOffset := pos
					name := string(data[pos : pos+nameLen])
					return name, nameOffset, true
				}
				pos += nameLen
			}
			return "", 0, false
		}
		pos += extDataLen
	}

	return "", 0, false
}

// desyncRelayWriter десинхронизирует первый TLS-пакет (ClientHello), разбивая его
// на 2 TCP-сегмента на границе SNI, чтобы обойти проверку ТСПУ без прокси.
type desyncRelayWriter struct {
	dst           io.Writer
	customDomains []string
	once          sync.Once
}

func newDesyncRelayWriter(dst io.Writer, customDomains []string) *desyncRelayWriter {
	return &desyncRelayWriter{
		dst:           dst,
		customDomains: customDomains,
	}
}

func (w *desyncRelayWriter) Write(p []byte) (int, error) {
	var splitErr error
	var didSplit bool

	w.once.Do(func() {
		sni, offset, ok := extractSNI(p)
		if ok && isDesyncTarget(sni, w.customDomains) {
			// Разделяем TCP ClientHello посреди SNI (ByeDPI 0+sm / Zapret midsld split-at-SNI):
			// Первый сегмент содержит префикс домена (напр. "google").
			// Второй сегмент несёт окончание домена (напр. "video.com").
			// ТСПУ не видит цельного имени заблокированного сервиса ни в одном пакете.
			splitPos := findSplitPos(offset, sni)
			if splitPos > 0 && splitPos < len(p) {
				Logf("DESYNC", "split-at-SNI: %s (pos=%d/%d len=%d)", sni, splitPos, offset, len(p))
				n1, err1 := w.dst.Write(p[:splitPos])
				if err1 != nil {
					splitErr = err1
					didSplit = true
					return
				}
				time.Sleep(2 * time.Millisecond)
				n2, err2 := w.dst.Write(p[splitPos:])
				if err2 != nil {
					splitErr = err2
					didSplit = true
					return
				}
				didSplit = true
				_ = n1 + n2
				return
			}
		}
	})

	if didSplit {
		if splitErr != nil {
			return 0, splitErr
		}
		return len(p), nil
	}

	return w.dst.Write(p)
}
