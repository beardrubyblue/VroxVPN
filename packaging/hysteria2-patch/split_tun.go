package tun

import (
	"context"
	"errors"
	"fmt"
	"os/exec"
	"strings"
	"time"

	"github.com/apernet/hysteria/app/v2/vroxroute"
	"github.com/miekg/dns"
	"github.com/sagernet/sing/common/buf"
	"github.com/sagernet/sing/common/metadata"
	"github.com/sagernet/sing/common/network"
)

const maxUDPDestinations = 64
const maxDNSQueriesPerFlow = 16

func (t *tunHandler) serveSelectedPackets(ctx context.Context, conn network.PacketConn) error {
	type relay struct {
		send  func([]byte) error
		close func() error
	}
	connections := make(map[metadata.Socksaddr]relay)
	defer func() {
		for _, connection := range connections {
			_ = connection.close()
		}
	}()
	stop := context.AfterFunc(ctx, func() { _ = conn.Close() })
	defer stop()
	packet := buf.NewPacket()
	defer packet.Release()
	var dnsQueries chan struct{}
	for {
		packet.Reset()
		address, err := conn.ReadPacket(packet)
		if err != nil {
			return err
		}
		if t.isRoutingDNS(address) {
			if dnsQueries == nil {
				dnsQueries = make(chan struct{}, maxDNSQueriesPerFlow)
			}
			query := new(dns.Msg)
			if query.Unpack(packet.Bytes()) != nil {
				continue
			}
			select {
			case dnsQueries <- struct{}{}:
				go func() {
					defer func() { <-dnsQueries }()
					t.replyDNS(conn, query, address)
				}()
			default:
				continue
			}
			continue
		}
		if connection, exists := connections[address]; exists {
			if err := connection.send(packet.Bytes()); err != nil {
				return err
			}
			continue
		}
		if len(connections) >= maxUDPDestinations {
			continue
		}
		target, allowed := t.policy.Target(address.Addr, fmt.Sprint(address.Port))
		if !allowed {
			continue
		}
		remote, err := t.HyClient.UDP()
		if err != nil {
			return err
		}
		connections[address] = relay{
			send:  func(data []byte) error { return remote.Send(data, target) },
			close: remote.Close,
		}
		go func() {
			defer conn.Close()
			for {
				reply, _, err := remote.Receive()
				if err != nil || conn.WritePacket(buf.As(reply), address) != nil {
					return
				}
			}
		}()
		if err := remote.Send(packet.Bytes(), target); err != nil {
			return err
		}
	}
}

func (t *tunHandler) isRoutingDNS(address metadata.Socksaddr) bool {
	return t.policy != nil && address.Port == 53 && address.Addr == t.policy.DNSAddress
}

func (t *tunHandler) replyDNS(conn network.PacketConn, query *dns.Msg, address metadata.Socksaddr) {
	reply := t.resolver.Resolve(query)
	_ = routing.WriteDNSPacket(reply, query, func(data []byte) error {
		return conn.WritePacket(buf.As(data), address)
	})
}

func configureRoutingDNS(iface, address string) (func(), error) {
	run := func(name string, args ...string) error {
		ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
		defer cancel()
		out, err := exec.CommandContext(ctx, name, args...).CombinedOutput()
		if err != nil {
			return fmt.Errorf("%s: %w: %s", name, err, strings.TrimSpace(string(out)))
		}
		return nil
	}
	revert := func() { _ = run("resolvectl", "revert", iface) }
	var resolvedError error
	if resolvedError = run("resolvectl", "dns", iface, address); resolvedError == nil {
		if resolvedError = run("resolvectl", "domain", iface, "~."); resolvedError == nil {
			return revert, nil
		}
		revert()
	}
	ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, "resolvconf", "-a", iface)
	cmd.Stdin = strings.NewReader("nameserver " + address + "\n")
	if out, err := cmd.CombinedOutput(); err != nil {
		return nil, errors.Join(resolvedError, fmt.Errorf("resolvconf: %w: %s", err, strings.TrimSpace(string(out))))
	}
	return func() { _ = run("resolvconf", "-d", iface) }, nil
}
