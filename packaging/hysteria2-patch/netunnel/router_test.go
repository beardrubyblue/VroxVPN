package netunnel

import (
	"net"
	"net/netip"
	"testing"

	"github.com/miekg/dns"
)

func TestRouterCIDRMatching(t *testing.T) {
	cidrs := []string{
		"77.88.0.0/18",     // Yandex
		"2a02:6b8::/32",     // Yandex IPv6
		"194.54.14.0/24",    // Sberbank
	}
	domains := []string{
		"kinopoisk.ru",
		"yandex.ru",
	}

	r := newRURouter(cidrs, domains)
	if r == nil {
		t.Fatal("expected router to be non-nil")
	}

	// 1. IP внутри RU-диапазона
	yandexIP := netip.MustParseAddr("77.88.55.66")
	if !r.isDirect(yandexIP) {
		t.Errorf("expected %s to be direct (RU CIDR)", yandexIP)
	}

	// 2. IP внутри RU IPv6
	yandexIPv6 := netip.MustParseAddr("2a02:6b8:c01::1")
	if !r.isDirect(yandexIPv6) {
		t.Errorf("expected %s to be direct (RU IPv6 CIDR)", yandexIPv6)
	}

	// 3. Зарубежный IP (Anthropic / Cloudflare)
	foreignIP := netip.MustParseAddr("104.18.2.1")
	if r.isDirect(foreignIP) {
		t.Errorf("expected %s to NOT be direct (foreign IP)", foreignIP)
	}

	// 4. Локальный IP
	localIP := netip.MustParseAddr("192.168.1.1")
	if r.isDirect(localIP) {
		t.Errorf("expected %s to NOT be direct", localIP)
	}
}

func TestRouterDNSObservation(t *testing.T) {
	domains := []string{"kinopoisk.ru", "sberbank.ru"}
	r := newRURouter(nil, domains)

	testIP := "198.51.100.42" // Произвольный внешний IP CDN
	addr := netip.MustParseAddr(testIP)

	// До DNS-ответа IP не должен быть direct
	if r.isDirect(addr) {
		t.Errorf("expected %s to NOT be direct before DNS answer", testIP)
	}

	// Формируем DNS-ответ для kinopoisk.ru -> 198.51.100.42
	msg := new(dns.Msg)
	msg.SetQuestion("tv.kinopoisk.ru.", dns.TypeA)
	msg.Response = true
	msg.Answer = append(msg.Answer, &dns.A{
		Hdr: dns.RR_Header{Name: "tv.kinopoisk.ru.", Rrtype: dns.TypeA, Class: dns.ClassINET, Ttl: 120},
		A:   net.ParseIP(testIP).To4(),
	})
	payload, err := msg.Pack()
	if err != nil {
		t.Fatalf("failed to pack dns msg: %v", err)
	}

	// Парсим ответ
	r.observeDNSResponse(payload)

	// Теперь IP должен быть direct!
	if !r.isDirect(addr) {
		t.Errorf("expected %s to be direct after DNS answer for kinopoisk.ru", testIP)
	}
}

func TestDomainMatching(t *testing.T) {
	domains := []string{"yandex.ru", "sber.ru"}
	r := newRURouter(nil, domains)

	if !r.domains.matchesDomain("yandex.ru") {
		t.Error("expected yandex.ru to match")
	}
	if !r.domains.matchesDomain("mail.yandex.ru") {
		t.Error("expected mail.yandex.ru to match")
	}
	if !r.domains.matchesDomain("sub.domain.sber.ru") {
		t.Error("expected sub.domain.sber.ru to match")
	}
	if r.domains.matchesDomain("notyandex.ru") {
		t.Error("expected notyandex.ru to NOT match")
	}
	if r.domains.matchesDomain("anthropic.com") {
		t.Error("expected anthropic.com to NOT match")
	}
}
