package netunnel

import (
	"net"
	"net/netip"
	"strings"
	"sync"
	"time"

	"github.com/miekg/dns"
)

// ruRouter инкапсулирует логику маршрутизации для российских IP и доменов (RU bypass).
// Позволяет держать туннель включённым на 100% (Kill Switch), но выпускать RU-трафик
// напрямую через физический интерфейс.
type ruRouter struct {
	// IPv4 префиксы, разбитые по первому октету (0..255) для поиска за <1 мкс.
	v4Buckets [256][]netip.Prefix
	// IPv6 префиксы.
	v6Prefixes []netip.Prefix

	// Доменный матчер и кэш DNS-ответов по TTL.
	domains *domainMatcher

	desyncEnabled bool
	desyncDomains []string
}

type domainMatcher struct {
	suffixes  map[string]struct{}
	mu        sync.RWMutex
	directIPs map[string]time.Time // IP -> время истечения
}

func newRURouter(cidrs []string, domains []string, desyncEnabled bool, desyncDomains []string) *ruRouter {
	if len(cidrs) == 0 && len(domains) == 0 && !desyncEnabled {
		return nil
	}

	r := &ruRouter{
		domains: &domainMatcher{
			suffixes:  make(map[string]struct{}, len(domains)+len(defaultDesyncDomains)+len(desyncDomains)),
			directIPs: make(map[string]time.Time),
		},
		desyncEnabled: desyncEnabled,
		desyncDomains: desyncDomains,
	}

	for _, d := range domains {
		d = strings.ToLower(strings.TrimSuffix(strings.TrimSpace(d), "."))
		if d != "" {
			r.domains.suffixes[d] = struct{}{}
		}
	}

	if desyncEnabled {
		for _, d := range defaultDesyncDomains {
			r.domains.suffixes[d] = struct{}{}
		}
		for _, d := range desyncDomains {
			d = strings.ToLower(strings.TrimSuffix(strings.TrimSpace(d), "."))
			if d != "" {
				r.domains.suffixes[d] = struct{}{}
			}
		}
	}

	for _, c := range cidrs {
		c = strings.TrimSpace(c)
		if c == "" {
			continue
		}
		prefix, err := netip.ParsePrefix(c)
		if err != nil {
			continue
		}
		if prefix.Addr().Is4() {
			first := prefix.Addr().As4()[0]
			r.v4Buckets[first] = append(r.v4Buckets[first], prefix)
		} else if prefix.Addr().Is6() {
			r.v6Prefixes = append(r.v6Prefixes, prefix)
		}
	}

	return r
}

func (r *ruRouter) isDirect(ip netip.Addr) bool {
	if r == nil || !ip.IsValid() {
		return false
	}

	// 1. Проверка по CIDR
	if ip.Is4() {
		first := ip.As4()[0]
		for _, prefix := range r.v4Buckets[first] {
			if prefix.Contains(ip) {
				return true
			}
		}
	} else if ip.Is6() {
		for _, prefix := range r.v6Prefixes {
			if prefix.Contains(ip) {
				return true
			}
		}
	}

	// 2. Проверка по доменному DNS-кэшу
	if r.domains != nil && r.domains.isDirectIP(ip.String()) {
		return true
	}

	return false
}

func (r *ruRouter) isDesyncEnabled() bool {
	return r != nil && r.desyncEnabled
}

var desyncCandidatePrefixes = func() []netip.Prefix {
	raw := []string{
		// Google / YouTube Global Cache & CDN (AS15169)
		"142.250.0.0/15",
		"172.217.0.0/16",
		"173.194.0.0/16",
		"74.125.0.0/16",
		"216.58.192.0/19",
		"209.85.128.0/17",
		"64.233.160.0/19",
		"66.102.0.0/20",
		"66.249.64.0/20",
		"72.14.192.0/18",
		"108.177.0.0/17",
		"172.253.0.0/16",
		"216.239.32.0/19",
		// Discord & Cloudflare media/CDN
		"162.158.0.0/15",
		"172.64.0.0/13",
		"104.16.0.0/13",
		"104.24.0.0/14",
		"198.41.128.0/17",
		// Google IPv6 (AS15169)
		"2001:4860::/32",
		"2404:6800::/32",
		"2607:f8b0::/32",
		"2800:3f0::/32",
		"2a00:1450::/32",
		"2c0f:fb50::/32",
	}
	var res []netip.Prefix
	for _, s := range raw {
		if p, err := netip.ParsePrefix(s); err == nil {
			res = append(res, p)
		}
	}
	return res
}()

func (r *ruRouter) isDesyncCandidate(ip netip.Addr) bool {
	if r == nil || !r.desyncEnabled || !ip.IsValid() {
		return false
	}
	if r.domains != nil && r.domains.isDirectIP(ip.String()) {
		return true
	}
	for _, p := range desyncCandidatePrefixes {
		if p.Contains(ip) {
			return true
		}
	}
	return false
}

func (r *ruRouter) getDesyncDomains() []string {
	if r == nil {
		return nil
	}
	return r.desyncDomains
}

func (r *ruRouter) isDirectDomain(domain string) bool {
	if r == nil || r.domains == nil {
		return false
	}
	return r.domains.matchesDomain(domain)
}

func (r *ruRouter) markDirectIP(ip string, ttlSeconds int) {
	if r == nil || r.domains == nil || ip == "" {
		return
	}
	if ttlSeconds < 60 {
		ttlSeconds = 60
	}
	r.domains.mu.Lock()
	defer r.domains.mu.Unlock()

	// Защита от переполнения памяти при долгой работе
	if len(r.domains.directIPs) > 1024 {
		now := time.Now()
		for k, exp := range r.domains.directIPs {
			if now.After(exp) {
				delete(r.domains.directIPs, k)
			}
		}
		if len(r.domains.directIPs) > 2048 {
			r.domains.directIPs = make(map[string]time.Time)
		}
	}
	r.domains.directIPs[ip] = time.Now().Add(time.Duration(ttlSeconds) * time.Second)
}

func (d *domainMatcher) matchesDomain(name string) bool {
	if d == nil || len(d.suffixes) == 0 {
		return false
	}
	name = strings.ToLower(strings.TrimSuffix(name, "."))
	for {
		if _, ok := d.suffixes[name]; ok {
			return true
		}
		idx := strings.IndexByte(name, '.')
		if idx == -1 {
			return false
		}
		name = name[idx+1:]
	}
}

// observeDNSResponse анализирует DNS-ответ: если домен совпал с ru_domains,
// запоминает выданные IP на время TTL.
func (r *ruRouter) observeDNSResponse(payload []byte) {
	if r == nil || r.domains == nil || len(r.domains.suffixes) == 0 {
		return
	}
	var msg dns.Msg
	if err := msg.Unpack(payload); err != nil {
		return
	}
	if len(msg.Question) == 0 || !r.domains.matchesDomain(msg.Question[0].Name) {
		return
	}
	now := time.Now()
	r.domains.mu.Lock()
	defer r.domains.mu.Unlock()

	// Защита от переполнения памяти при долгой работе (iOS jetsam / macOS)
	if len(r.domains.directIPs) > 1024 {
		for k, exp := range r.domains.directIPs {
			if now.After(exp) {
				delete(r.domains.directIPs, k)
			}
		}
		if len(r.domains.directIPs) > 2048 {
			r.domains.directIPs = make(map[string]time.Time)
		}
	}

	for _, rr := range msg.Answer {
		var ip net.IP
		var ttl uint32
		switch rec := rr.(type) {
		case *dns.A:
			ip, ttl = rec.A, rec.Hdr.Ttl
		case *dns.AAAA:
			ip, ttl = rec.AAAA, rec.Hdr.Ttl
		default:
			continue
		}
		if ttl < 60 {
			ttl = 60 // минимум 60 секунд
		}
		r.domains.directIPs[ip.String()] = now.Add(time.Duration(ttl) * time.Second)
		Logf("DNS", "Intercepted %s -> %s (TTL %ds) [DIRECT]", msg.Question[0].Name, ip.String(), ttl)
	}
}

func (d *domainMatcher) isDirectIP(ip string) bool {
	if d == nil {
		return false
	}
	d.mu.RLock()
	expiry, ok := d.directIPs[ip]
	d.mu.RUnlock()
	if !ok {
		return false
	}
	if time.Now().After(expiry) {
		d.mu.Lock()
		delete(d.directIPs, ip)
		d.mu.Unlock()
		return false
	}
	return true
}
