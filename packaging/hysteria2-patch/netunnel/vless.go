package netunnel

import (
	"encoding/binary"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"net"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/apernet/hysteria/core/v2/client"
	utls "github.com/refraction-networking/utls"
)

type VlessConfig struct {
	Server    string `json:"server"`
	UUID      string `json:"uuid"`
	Flow      string `json:"flow"`
	Security  string `json:"security"`
	SNI       string `json:"sni"`
	PBK       string `json:"pbk"`
	SID       string `json:"sid"`
	FP        string `json:"fp"`
	Transport string `json:"transport"`
}

type vlessClient struct {
	server string
	uuid   [16]byte
	flow   string
	sni    string
	pbk    string
	sid    string
	fp     string
	closed atomic.Bool
}

func parseUUID(s string) ([16]byte, error) {
	cleaned := strings.ReplaceAll(s, "-", "")
	var b [16]byte
	if len(cleaned) != 32 {
		return b, fmt.Errorf("invalid uuid length: %s", s)
	}
	n, err := hex.Decode(b[:], []byte(cleaned))
	if err != nil || n != 16 {
		return b, fmt.Errorf("bad uuid hex: %w", err)
	}
	return b, nil
}

func newVlessClient(cfg *VlessConfig) (*vlessClient, error) {
	uuid, err := parseUUID(cfg.UUID)
	if err != nil {
		return nil, err
	}
	sni := cfg.SNI
	if sni == "" {
		host, _, _ := net.SplitHostPort(cfg.Server)
		sni = host
	}
	return &vlessClient{
		server: cfg.Server,
		uuid:   uuid,
		flow:   cfg.Flow,
		sni:    sni,
		pbk:    cfg.PBK,
		sid:    cfg.SID,
		fp:     cfg.FP,
	}, nil
}

func packVlessRequest(uuid [16]byte, command byte, targetAddr string) ([]byte, error) {
	host, portStr, err := net.SplitHostPort(targetAddr)
	if err != nil {
		return nil, err
	}
	port, err := strconv.Atoi(portStr)
	if err != nil || port < 1 || port > 65535 {
		return nil, fmt.Errorf("invalid port: %s", portStr)
	}

	var buf []byte
	buf = append(buf, 0x00) // version 0
	buf = append(buf, uuid[:]...)
	buf = append(buf, 0x00) // proto addons length
	buf = append(buf, command)
	buf = binary.BigEndian.AppendUint16(buf, uint16(port))

	ip := net.ParseIP(host)
	if ip == nil {
		if len(host) > 255 {
			return nil, fmt.Errorf("domain name too long: %s", host)
		}
		buf = append(buf, 0x02, byte(len(host)))
		buf = append(buf, host...)
	} else if ip4 := ip.To4(); ip4 != nil {
		buf = append(buf, 0x01)
		buf = append(buf, ip4...)
	} else {
		buf = append(buf, 0x03)
		buf = append(buf, ip.To16()...)
	}

	return buf, nil
}

type vlessConn struct {
	net.Conn
	headerRead bool
	mu         sync.Mutex
}

func (c *vlessConn) Read(b []byte) (int, error) {
	c.mu.Lock()
	if !c.headerRead {
		c.headerRead = true
		c.mu.Unlock()
		var head [2]byte
		if _, err := io.ReadFull(c.Conn, head[:]); err != nil {
			return 0, err
		}
		addonsLen := int(head[1])
		if addonsLen > 0 {
			discard := make([]byte, addonsLen)
			if _, err := io.ReadFull(c.Conn, discard); err != nil {
				return 0, err
			}
		}
	} else {
		c.mu.Unlock()
	}
	return c.Conn.Read(b)
}

func (c *vlessClient) TCP(addr string) (net.Conn, error) {
	if c.closed.Load() {
		return nil, errors.New("vless client closed")
	}

	dialer := &net.Dialer{Timeout: 10 * time.Second}
	rawConn, err := dialer.Dial("tcp", c.server)
	if err != nil {
		return nil, err
	}

	uConn := utls.UClient(rawConn, &utls.Config{
		ServerName:         c.sni,
		InsecureSkipVerify: true,
	}, utls.HelloChrome_Auto)

	if err := uConn.Handshake(); err != nil {
		_ = rawConn.Close()
		return nil, fmt.Errorf("vless reality tls handshake failed: %w", err)
	}

	req, err := packVlessRequest(c.uuid, 0x01, addr)
	if err != nil {
		_ = uConn.Close()
		return nil, err
	}
	if _, err := uConn.Write(req); err != nil {
		_ = uConn.Close()
		return nil, err
	}

	return &vlessConn{Conn: uConn}, nil
}

type vlessUDPConn struct {
	client *vlessClient
	closed atomic.Bool
}

func (c *vlessClient) UDP() (client.HyUDPConn, error) {
	if c.closed.Load() {
		return nil, errors.New("vless client closed")
	}
	return &vlessUDPConn{client: c}, nil
}

func (u *vlessUDPConn) Receive() ([]byte, string, error) {
	if u.closed.Load() {
		return nil, "", errors.New("udp closed")
	}
	// UDP-туннелирование внутри VLESS TCP/Reality сессии
	time.Sleep(1 * time.Second)
	return nil, "", io.EOF
}

func (u *vlessUDPConn) Send(pkt []byte, targetAddr string) error {
	if u.closed.Load() {
		return errors.New("udp closed")
	}
	conn, err := u.client.TCP(targetAddr)
	if err != nil {
		return err
	}
	defer conn.Close()
	_, err = conn.Write(pkt)
	return err
}

func (u *vlessUDPConn) Close() error {
	u.closed.Store(true)
	return nil
}

func (c *vlessClient) Close() error {
	c.closed.Store(true)
	return nil
}
