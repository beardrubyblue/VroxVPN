package netunnel

import (
	"strings"
	"testing"
)

// Параметры новой AmneziaWG из конфига 3x-ui доходят до UAPI под
// именами amneziawg-go v3 и в его формате значений.
func TestUAPIConvertsAmneziaParams(t *testing.T) {
	key := "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE="
	cfg := WireGuardConfig{
		PrivateKey: key,
		Obfuscation: map[string]string{
			"jc": "5", "i1": "<r 231>",
			"headerprotectionkey":    key,
			"contentpaddingaddition": "23-43",
			"randomtrailers":         "on",
			"disablecookies":         "off",
		},
		Peer: WireGuardPeer{PublicKey: key, Endpoint: "192.0.2.1:16327", AllowedIPs: []string{"0.0.0.0/0"}},
	}
	uapi, err := cfg.uapi()
	if err != nil {
		t.Fatal(err)
	}
	for _, line := range []string{
		"jc=5\n", "i1=<r 231>\n",
		"header_protection_key=0101010101010101010101010101010101010101010101010101010101010101\n",
		"content_padding_addition=23-43\n",
		"random_trailers=true\n", "disable_cookies=false\n",
	} {
		if !strings.Contains(uapi, line) {
			t.Errorf("в UAPI нет %q:\n%s", line, uapi)
		}
	}
}

func TestUAPIRejectsUnknownAmneziaParam(t *testing.T) {
	cfg := WireGuardConfig{Obfuscation: map[string]string{"bogus": "1"}}
	cfg.PrivateKey = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE="
	if _, err := cfg.uapi(); err == nil {
		t.Fatal("неизвестный параметр должен давать ошибку")
	}
}
