package routing

import (
	"bytes"
	"errors"
	"io"
	"net"
	"net/http"
	"net/netip"
	"testing"

	"github.com/miekg/dns"
)

type transportFunc func(*http.Request) (*http.Response, error)

func (fn transportFunc) RoundTrip(req *http.Request) (*http.Response, error) {
	return fn(req)
}

func testPolicy(t *testing.T) *Policy {
	t.Helper()
	policy, err := New(Config{
		ProxyDomains: []string{"youtube.com", "full:oauth2.googleapis.com"},
		ProxyCIDRs:   []string{"149.154.160.0/20", "2001:67c:4e8::/48"},
		DNSAddress:   "100.100.100.105", DomainRouteV4: "198.18.0.0/15",
		DomainRouteV6: "fd76:726f:7856::/96",
	})
	if err != nil {
		t.Fatal(err)
	}
	return policy
}

func testDNS(t *testing.T, answer string, calls *int) *http.Client {
	t.Helper()
	return &http.Client{Transport: transportFunc(func(req *http.Request) (*http.Response, error) {
		*calls = *calls + 1
		wire, err := io.ReadAll(req.Body)
		if err != nil {
			return nil, err
		}
		query := new(dns.Msg)
		if err := query.Unpack(wire); err != nil {
			return nil, err
		}
		reply := new(dns.Msg).SetReply(query)
		if answer != "" && query.Question[0].Qtype == dns.TypeA {
			rr, err := dns.NewRR(query.Question[0].Name + " 60 IN A " + answer)
			if err != nil {
				return nil, err
			}
			reply.Answer = []dns.RR{rr}
		}
		wire, err = reply.Pack()
		if err != nil {
			return nil, err
		}
		return &http.Response{StatusCode: http.StatusOK, Body: io.NopCloser(bytes.NewReader(wire))}, nil
	})}
}

func TestSharedAddressRoutesByName(t *testing.T) {
	policy := testPolicy(t)
	var direct, tunneled int
	resolver := &Resolver{policy: policy, pending: make(chan struct{}, 1),
		direct: testDNS(t, "203.0.113.10", &direct), tunneled: testDNS(t, "203.0.113.10", &tunneled)}
	query := new(dns.Msg)
	proxied := resolver.Resolve(query.SetQuestion("www.youtube.com.", dns.TypeA)).Answer[0].(*dns.A)
	if address, yes := policy.Target(netip.MustParseAddr(proxied.A.String()), "443"); !yes || address != "www.youtube.com:443" {
		t.Fatalf("protected address: %q, allowed %v", address, yes)
	}
	outside := resolver.Resolve(query.SetQuestion("ordinary.example.", dns.TypeA)).Answer[0].(*dns.A)
	if outside.A.String() != "203.0.113.10" || direct != 1 || tunneled != 1 {
		t.Fatalf("direct result %v, direct calls %d, tunnel calls %d", outside, direct, tunneled)
	}
	if _, yes := policy.Target(netip.MustParseAddr(outside.A.String()), "443"); yes {
		t.Fatal("shared real address must not become a proxy route")
	}
	if !policy.MatchesDomain("OAuth2.GoogleAPIs.Com.") || policy.MatchesDomain("x.oauth2.googleapis.com.") ||
		policy.MatchesDomain("evil-youtube.com.") {
		t.Fatal("exact or suffix domain semantics were not respected")
	}
	for _, address := range []string{"149.154.160.2", "2001:67c:4e8::1"} {
		if target, yes := policy.Target(netip.MustParseAddr(address), "443"); !yes || target != net.JoinHostPort(address, "443") {
			t.Fatalf("explicit IP %s: %q", address, target)
		}
	}
}

func TestNoDirectFallbackForProtectedDNS(t *testing.T) {
	policy := testPolicy(t)
	var calls int
	resolver := &Resolver{policy: policy, pending: make(chan struct{}, 1), direct: testDNS(t, "203.0.113.10", &calls),
		tunneled: &http.Client{Transport: transportFunc(func(*http.Request) (*http.Response, error) {
			return nil, errors.New("tunnel offline")
		})}}
	query := new(dns.Msg).SetQuestion("youtube.com.", dns.TypeA)
	if reply := resolver.Resolve(query); reply.Rcode != dns.RcodeServerFailure || calls != 0 {
		t.Fatalf("protected query returned %v and made %d direct requests", reply.Rcode, calls)
	}
	if _, yes := policy.Target(netip.MustParseAddr("198.18.0.1"), "443"); yes {
		t.Fatal("unassigned synthetic address must not be forwarded")
	}
}
