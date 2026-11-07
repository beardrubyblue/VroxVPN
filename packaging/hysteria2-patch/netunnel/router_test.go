package netunnel

import (
	"net"
	"net/netip"
	"testing"
	"time"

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

	r := newRURouter(cidrs, domains, false, nil)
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
	r := newRURouter(nil, domains, false, nil)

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
	r := newRURouter(nil, domains, false, nil)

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

func TestRouterDNSCachePruning(t *testing.T) {
	domains := []string{"example.ru"}
	r := newRURouter(nil, domains, false, nil)

	// Добавляем 1050 фиктивных IP в кэш
	r.domains.mu.Lock()
	now := time.Now()
	for i := 0; i < 1050; i++ {
		ip := net.IPv4(10, 0, byte(i/256), byte(i%256)).String()
		// Первые 600 просрочены, остальные валидны
		if i < 600 {
			r.domains.directIPs[ip] = now.Add(-10 * time.Second)
		} else {
			r.domains.directIPs[ip] = now.Add(120 * time.Second)
		}
	}
	r.domains.mu.Unlock()

	// Вызываем observeDNSResponse для нового ответа — это должно запустить прунинг
	msg := new(dns.Msg)
	msg.SetQuestion("test.example.ru.", dns.TypeA)
	msg.Response = true
	msg.Answer = append(msg.Answer, &dns.A{
		Hdr: dns.RR_Header{Name: "test.example.ru.", Rrtype: dns.TypeA, Class: dns.ClassINET, Ttl: 60},
		A:   net.ParseIP("192.0.2.1").To4(),
	})
	payload, err := msg.Pack()
	if err != nil {
		t.Fatalf("failed to pack dns msg: %v", err)
	}
	r.observeDNSResponse(payload)

	r.domains.mu.RLock()
	cacheLen := len(r.domains.directIPs)
	r.domains.mu.RUnlock()

	// Было 1050 + 1, но 600 просроченных должны были удалиться -> осталось <= 451
	if cacheLen > 500 {
		t.Errorf("expected pruned cache to be <= 500 entries, got %d", cacheLen)
	}
}

func TestRouterDpiDesyncEnablesTargetDomains(t *testing.T) {
	r := newRURouter(nil, nil, true, []string{"mycustomsite.org"})
	if !r.isDesyncEnabled() {
		t.Fatal("expected isDesyncEnabled to be true")
	}
	if !r.domains.matchesDomain("rr1---sn-4g5ednks.googlevideo.com") {
		t.Error("expected googlevideo.com to match")
	}
	if !r.domains.matchesDomain("discord.gg") {
		t.Error("expected discord.gg to match")
	}
	if !r.domains.matchesDomain("sub.mycustomsite.org") {
		t.Error("expected mycustomsite.org to match")
	}
	if r.domains.matchesDomain("anthropic.com") {
		t.Error("expected anthropic.com to NOT match")
	}
}

func TestRouterMarkDirectIP(t *testing.T) {
	r := newRURouter(nil, nil, true, nil)
	addr := netip.MustParseAddr("173.194.222.100")
	if r.isDirect(addr) {
		t.Errorf("expected %s to NOT be direct before marking", addr)
	}

	if !r.isDirectDomain("rr2---sn-4g5ednks.googlevideo.com") {
		t.Error("expected googlevideo.com domain to be direct")
	}

	r.markDirectIP("173.194.222.100", 300)
	if !r.isDirect(addr) {
		t.Errorf("expected %s to be direct after markDirectIP", addr)
	}
}

func TestRouterDesyncCandidateIP(t *testing.T) {
	r := newRURouter(nil, nil, true, nil)

	googleIP := netip.MustParseAddr("142.250.74.14")
	if !r.isDesyncCandidate(googleIP) {
		t.Errorf("expected %s to be desync candidate", googleIP)
	}

	googleIP2 := netip.MustParseAddr("172.217.16.206")
	if !r.isDesyncCandidate(googleIP2) {
		t.Errorf("expected %s to be desync candidate", googleIP2)
	}

	discordIP := netip.MustParseAddr("162.158.5.10")
	if !r.isDesyncCandidate(discordIP) {
		t.Errorf("expected %s to be desync candidate", discordIP)
	}

	googleIPv6 := netip.MustParseAddr("2a00:1450:4001:26::6")
	if !r.isDesyncCandidate(googleIPv6) {
		t.Errorf("expected IPv6 %s to be desync candidate", googleIPv6)
	}

	googleIPv6_2 := netip.MustParseAddr("2001:4860:4860::8888")
	if !r.isDesyncCandidate(googleIPv6_2) {
		t.Errorf("expected IPv6 %s to be desync candidate", googleIPv6_2)
	}

	nonCandidate := netip.MustParseAddr("93.184.216.34")
	if r.isDesyncCandidate(nonCandidate) {
		t.Errorf("expected %s to NOT be desync candidate", nonCandidate)
	}

	// Когда desync выключен — не кандидат
	rDisabled := newRURouter([]string{"77.88.0.0/18"}, nil, false, nil)
	if rDisabled.isDesyncCandidate(googleIP) {
		t.Errorf("expected %s to NOT be candidate when desync is disabled", googleIP)
	}
}

