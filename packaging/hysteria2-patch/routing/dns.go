package routing

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/netip"
	"time"

	"github.com/miekg/dns"
)

const (
	dohURL          = "https://cloudflare-dns.com/dns-query"
	dohAddress      = "cloudflare-dns.com:443"
	dohMime         = "application/dns-message"
	dnsTimeout      = 5 * time.Second
	domainTTL       = 30
	maxDNSExchanges = 64
)

var (
	cloudflarePrimary   = netip.MustParseAddr("1.1.1.1")
	cloudflareSecondary = netip.MustParseAddr("1.0.0.1")
)

type Resolver struct {
	policy           *Policy
	direct, tunneled *http.Client
	pending          chan struct{}
}

func NewResolver(p *Policy, dialTunnel func(string) (net.Conn, error)) *Resolver {
	return &Resolver{
		policy: p, pending: make(chan struct{}, maxDNSExchanges),
		direct: dohClient(func(ctx context.Context, _, _ string) (net.Conn, error) {
			// IP literals avoid recursion through the DNS listener.
			dialer := net.Dialer{Timeout: dnsTimeout / 2}
			conn, err := dialer.DialContext(ctx, "tcp", net.JoinHostPort(cloudflarePrimary.String(), "443"))
			if err == nil {
				return conn, nil
			}
			return dialer.DialContext(ctx, "tcp", net.JoinHostPort(cloudflareSecondary.String(), "443"))
		}),
		tunneled: dohClient(func(_ context.Context, _, _ string) (net.Conn, error) {
			return dialTunnel(dohAddress)
		}),
	}
}

func dohClient(dial func(context.Context, string, string) (net.Conn, error)) *http.Client {
	return &http.Client{Timeout: dnsTimeout, Transport: &http.Transport{
		DialContext: dial, ForceAttemptHTTP2: true, IdleConnTimeout: 45 * time.Second,
		TLSHandshakeTimeout: dnsTimeout,
	}, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
}

func (r *Resolver) Close() {
	r.direct.CloseIdleConnections()
	r.tunneled.CloseIdleConnections()
}

func udpSize(query *dns.Msg) int {
	if opt := query.IsEdns0(); opt != nil {
		return min(1232, max(dns.MinMsgSize, int(opt.UDPSize())))
	}
	return dns.MinMsgSize
}

func (r *Resolver) Resolve(query *dns.Msg) *dns.Msg {
	reply := new(dns.Msg).SetReply(query)
	reply.RecursionAvailable = true
	if len(query.Question) != 1 || query.Response || query.Opcode != dns.OpcodeQuery {
		reply.Rcode = dns.RcodeFormatError
		return reply
	}
	q := query.Question[0]
	if q.Qclass != dns.ClassINET {
		reply.Rcode = dns.RcodeRefused
		return reply
	}
	client := r.direct
	proxy := r.policy.MatchesDomain(q.Name)
	if proxy {
		client = r.tunneled
	}
	select {
	case r.pending <- struct{}{}:
		defer func() { <-r.pending }()
	default:
		reply.Rcode = dns.RcodeServerFailure
		return reply
	}
	result, err := exchange(client, query)
	if err != nil {
		reply.Rcode = dns.RcodeServerFailure
		return reply
	}
	if !proxy || result.Rcode != dns.RcodeSuccess {
		return result
	}
	switch q.Qtype {
	case dns.TypeHTTPS, dns.TypeSVCB, dns.TypeANY:
		// A real address hint or alternate service name could bypass the TUN.
		return reply
	case dns.TypeA, dns.TypeAAAA:
		ipv6 := q.Qtype == dns.TypeAAAA
		if (!ipv6 || r.policy.v6.IsValid()) && hasAddress(result, q) {
			address, err := r.policy.allocate(q.Name, ipv6)
			if err != nil {
				reply.Rcode = dns.RcodeServerFailure
				return reply
			}
			header := dns.RR_Header{Name: q.Name, Rrtype: q.Qtype, Class: q.Qclass, Ttl: domainTTL}
			if ipv6 {
				reply.Answer = []dns.RR{&dns.AAAA{Hdr: header, AAAA: address.AsSlice()}}
			} else {
				reply.Answer = []dns.RR{&dns.A{Hdr: header, A: address.AsSlice()}}
			}
		}
		return reply
	default:
		return result
	}
}

func hasAddress(reply *dns.Msg, query dns.Question) bool {
	name := normalize(query.Name)
	for range len(reply.Answer) {
		for _, answer := range reply.Answer {
			if normalize(answer.Header().Name) == name && answer.Header().Rrtype == query.Qtype {
				return true
			}
		}
		var next string
		for _, answer := range reply.Answer {
			if alias, ok := answer.(*dns.CNAME); ok && normalize(alias.Hdr.Name) == name {
				next = normalize(alias.Target)
				break
			}
		}
		if next == "" || next == name {
			return false
		}
		name = next
	}
	return false
}

func exchange(client *http.Client, query *dns.Msg) (*dns.Msg, error) {
	// RFC 8484 uses a zero ID for DNS messages carried over HTTPS. The
	// local UDP/TCP exchange still needs the ID chosen by the system.
	request := *query
	request.Id = 0
	wire, err := request.Pack()
	if err != nil {
		return nil, err
	}
	req, err := http.NewRequest(http.MethodPost, dohURL, bytes.NewReader(wire))
	if err != nil {
		return nil, err
	}
	req.Header.Set("Content-Type", dohMime)
	req.Header.Set("Accept", dohMime)
	response, err := client.Do(req)
	if err != nil {
		return nil, err
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK {
		return nil, fmt.Errorf("DNS over HTTPS returned %d", response.StatusCode)
	}
	data, err := io.ReadAll(io.LimitReader(response.Body, dns.MaxMsgSize+1))
	if err != nil || len(data) > dns.MaxMsgSize {
		return nil, errors.New("invalid DNS over HTTPS response size")
	}
	reply := new(dns.Msg)
	if err := reply.Unpack(data); err != nil {
		return nil, err
	}
	if !reply.Response || reply.Id != request.Id || len(reply.Question) != 1 ||
		normalize(reply.Question[0].Name) != normalize(query.Question[0].Name) ||
		reply.Question[0].Qclass != query.Question[0].Qclass ||
		reply.Question[0].Qtype != query.Question[0].Qtype {
		return nil, errors.New("DNS response does not match the query")
	}
	reply.Id = query.Id
	return reply, nil
}
