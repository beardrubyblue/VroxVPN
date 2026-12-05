// Package routing implements the same domain and address policy in both TUN engines.
package routing

import (
	"crypto/sha256"
	"encoding/binary"
	"fmt"
	"net"
	"net/netip"
	"strings"
	"sync"
)

type Config struct {
	ProxyDomains  []string `json:"proxyDomains" mapstructure:"proxyDomains"`
	ProxyCIDRs    []string `json:"proxyCidrs" mapstructure:"proxyCidrs"`
	DNSAddress    string   `json:"dnsAddress" mapstructure:"dnsAddress"`
	DomainRouteV4 string   `json:"domainRouteV4" mapstructure:"domainRouteV4"`
	DomainRouteV6 string   `json:"domainRouteV6" mapstructure:"domainRouteV6"`
}

const maxDomainAddresses = 8192

type domainAddress struct {
	name string
	ipv6 bool
}

type Policy struct {
	DNSAddress netip.Addr
	v4, v6     netip.Prefix
	tunnelIPs  []netip.Prefix
	exact      map[string]bool
	suffixes   map[string]bool
	mu         sync.RWMutex
	addresses  map[domainAddress]netip.Addr
	names      map[netip.Addr]string
}

func New(config Config) (*Policy, error) {
	dnsAddress, err := netip.ParseAddr(config.DNSAddress)
	if err != nil || !dnsAddress.Is4() {
		return nil, fmt.Errorf("invalid routing DNS address %q", config.DNSAddress)
	}
	v4, err := netip.ParsePrefix(config.DomainRouteV4)
	if err != nil || !v4.Addr().Is4() || v4.Bits() < 15 || v4.Bits() > 19 {
		return nil, fmt.Errorf("invalid IPv4 domain route %q", config.DomainRouteV4)
	}
	p := &Policy{
		DNSAddress: dnsAddress, v4: v4.Masked(),
		exact: make(map[string]bool), suffixes: make(map[string]bool),
		addresses: make(map[domainAddress]netip.Addr), names: make(map[netip.Addr]string),
	}
	if config.DomainRouteV6 != "" {
		v6, err := netip.ParsePrefix(config.DomainRouteV6)
		if err != nil || !v6.Addr().Is6() || v6.Bits() < 96 || v6.Bits() > 115 {
			return nil, fmt.Errorf("invalid IPv6 domain route %q", config.DomainRouteV6)
		}
		p.v6 = v6.Masked()
	}
	for _, entry := range config.ProxyDomains {
		domain, exact := strings.CutPrefix(entry, "full:")
		name := normalize(domain)
		if name == "" || strings.ContainsAny(name, ":/* ") {
			return nil, fmt.Errorf("invalid proxy domain %q", entry)
		}
		if exact {
			p.exact[name] = true
		} else {
			p.suffixes[name] = true
		}
	}
	for _, entry := range config.ProxyCIDRs {
		prefix, err := netip.ParsePrefix(entry)
		if err != nil || prefix.Bits() == 0 || prefix.Contains(cloudflarePrimary) || prefix.Contains(cloudflareSecondary) {
			return nil, fmt.Errorf("invalid proxy prefix %q", entry)
		}
		p.tunnelIPs = append(p.tunnelIPs, prefix.Masked())
	}
	return p, nil
}

func normalize(name string) string {
	return strings.ToLower(strings.TrimSuffix(strings.TrimSpace(name), "."))
}

func (p *Policy) MatchesDomain(name string) bool {
	name = normalize(name)
	if p.exact[name] {
		return true
	}
	for {
		if p.suffixes[name] {
			return true
		}
		_, suffix, more := strings.Cut(name, ".")
		if !more {
			return false
		}
		name = suffix
	}
}

// Target converts an address captured by the selective TUN to its Hysteria destination.
func (p *Policy) Target(address netip.Addr, port string) (string, bool) {
	address = address.Unmap()
	if p.v4.Contains(address) || p.v6.Contains(address) {
		p.mu.RLock()
		name, found := p.names[address]
		p.mu.RUnlock()
		return net.JoinHostPort(name, port), found
	}
	for _, prefix := range p.tunnelIPs {
		if prefix.Contains(address) {
			return net.JoinHostPort(address.String(), port), true
		}
	}
	return "", false
}

func (p *Policy) allocate(name string, ipv6 bool) (netip.Addr, error) {
	entry := domainAddress{normalize(name), ipv6}
	prefix := p.v4
	if ipv6 {
		prefix = p.v6
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	if address, found := p.addresses[entry]; found {
		return address, nil
	}
	if len(p.addresses) >= maxDomainAddresses {
		return netip.Addr{}, fmt.Errorf("domain routing address pool is full")
	}
	hash := sha256.Sum256([]byte(entry.name))
	mask := uint32((uint64(1) << (prefix.Addr().BitLen() - prefix.Bits())) - 1)
	start := binary.BigEndian.Uint32(hash[:4]) & mask
	for offset := uint32(0); offset <= maxDomainAddresses+2 && offset <= mask; offset++ {
		index := (start + offset) & mask
		if index == 0 || index == mask {
			continue
		}
		address := addressAt(prefix.Addr(), index)
		if _, used := p.names[address]; !used {
			p.names[address] = entry.name
			p.addresses[entry] = address
			return address, nil
		}
	}
	return netip.Addr{}, fmt.Errorf("domain routing address pool is full")
}

func addressAt(base netip.Addr, offset uint32) netip.Addr {
	bytes := base.AsSlice()
	part := bytes[len(bytes)-4:]
	binary.BigEndian.PutUint32(part, binary.BigEndian.Uint32(part)+offset)
	address, _ := netip.AddrFromSlice(bytes)
	return address
}
