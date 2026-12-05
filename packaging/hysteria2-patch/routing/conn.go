package routing

import (
	"encoding/binary"
	"io"
	"net"
	"time"

	"github.com/miekg/dns"
)

func WriteDNSPacket(reply, query *dns.Msg, write func([]byte) error) error {
	reply.Truncate(udpSize(query))
	wire, err := reply.Pack()
	if err != nil {
		return err
	}
	return write(wire)
}

// ServeConn handles a DNS flow captured by a virtual packet-tunnel interface.
func (r *Resolver) ServeConn(conn net.Conn, tcp bool) {
	defer conn.Close()
	buffer := make([]byte, 4096)
	for {
		if err := conn.SetReadDeadline(time.Now().Add(dnsTimeout)); err != nil {
			return
		}
		var wire []byte
		if tcp {
			var header [2]byte
			if _, err := io.ReadFull(conn, header[:]); err != nil {
				return
			}
			size := int(binary.BigEndian.Uint16(header[:]))
			if size > len(buffer) {
				buffer = make([]byte, size)
			}
			wire = buffer[:size]
			if _, err := io.ReadFull(conn, wire); err != nil {
				return
			}
		} else {
			n, err := conn.Read(buffer)
			if err != nil {
				return
			}
			wire = buffer[:n]
		}
		query := new(dns.Msg)
		if err := query.Unpack(wire); err != nil {
			return
		}
		reply := r.Resolve(query)
		if !tcp {
			reply.Truncate(udpSize(query))
		}
		data, err := reply.Pack()
		if err != nil || len(data) > dns.MaxMsgSize || conn.SetWriteDeadline(time.Now().Add(dnsTimeout)) != nil {
			return
		}
		if tcp {
			data = append(binary.BigEndian.AppendUint16(nil, uint16(len(data))), data...)
		}
		if _, err := conn.Write(data); err != nil {
			return
		}
	}
}
