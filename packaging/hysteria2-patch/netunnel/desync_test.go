package netunnel

import (
	"bytes"
	"testing"
)

// craftTestClientHello собирает минимальный валидный TLS 1.3 ClientHello с заданным SNI.
func craftTestClientHello(sni string) []byte {
	var body []byte
	// Handshake version (TLS 1.2 in ClientHello)
	body = append(body, 0x03, 0x03)
	// Random (32 bytes)
	body = append(body, make([]byte, 32)...)
	// Session ID length 0
	body = append(body, 0x00)
	// Cipher suites: 1 suite (TLS_AES_128_GCM_SHA256 = 0x1301)
	body = append(body, 0x00, 0x02, 0x13, 0x01)
	// Compression methods: 1 method (null = 0x00)
	body = append(body, 0x01, 0x00)

	// SNI Extension
	sniBytes := []byte(sni)
	var extData []byte
	// Server Name list length
	extData = append(extData, byte(len(sniBytes)+3>>8), byte(len(sniBytes)+3))
	// Name type: 0 (host_name)
	extData = append(extData, 0x00)
	// Name length
	extData = append(extData, byte(len(sniBytes)>>8), byte(len(sniBytes)))
	extData = append(extData, sniBytes...)

	// Extension header: Type 0 (server_name), length
	var extensions []byte
	extensions = append(extensions, 0x00, 0x00)
	extensions = append(extensions, byte(len(extData)>>8), byte(len(extData)))
	extensions = append(extensions, extData...)

	// Extensions total length
	body = append(body, byte(len(extensions)>>8), byte(len(extensions)))
	body = append(body, extensions...)

	// Handshake header: Type 1 (ClientHello), 3 bytes length
	var handshake []byte
	handshake = append(handshake, 0x01)
	handshake = append(handshake, 0x00, byte(len(body)>>8), byte(len(body)))
	handshake = append(handshake, body...)

	// TLS Record header: ContentType 0x16 (Handshake), Version 0x0301 (TLS 1.0), length
	var record []byte
	record = append(record, 0x16, 0x03, 0x01)
	record = append(record, byte(len(handshake)>>8), byte(len(handshake)))
	record = append(record, handshake...)

	return record
}

func TestExtractSNI(t *testing.T) {
	testDomain := "googlevideo.com"
	packet := craftTestClientHello(testDomain)

	sni, offset, ok := extractSNI(packet)
	if !ok {
		t.Fatalf("expected extractSNI to return ok=true")
	}
	if sni != testDomain {
		t.Errorf("got sni %q, want %q", sni, testDomain)
	}
	if string(packet[offset:offset+len(testDomain)]) != testDomain {
		t.Errorf("offset did not point to domain string: %q", string(packet[offset:offset+len(testDomain)]))
	}
}

func TestIsDesyncTarget(t *testing.T) {
	cases := []struct {
		domain string
		want   bool
	}{
		{"rr1---sn-4g5ednks.googlevideo.com", true},
		{"www.youtube.com", true},
		{"s.youtube.com", true},
		{"youtubei.googleapis.com", false},
		{"oauthaccountmanager.googleapis.com", false},
		{"effects.usercontent.youtube.com", true},
		{"discord.gg", true},
		{"gateway.discord.gg", true},
		{"sberbank.ru", false},
		{"gosuslugi.ru", false},
		{"api.anthropic.com", false},
	}

	for _, tc := range cases {
		got := isDesyncTarget(tc.domain, nil)
		if got != tc.want {
			t.Errorf("isDesyncTarget(%q) = %v, want %v", tc.domain, got, tc.want)
		}
	}
}

type recordingWriter struct {
	writes [][]byte
}

func (r *recordingWriter) Write(p []byte) (int, error) {
	dup := make([]byte, len(p))
	copy(dup, p)
	r.writes = append(r.writes, dup)
	return len(p), nil
}

func TestDesyncRelayWriterSplitsTarget(t *testing.T) {
	packet := craftTestClientHello("rr2---sn-4g5ednks.googlevideo.com")
	rec := &recordingWriter{}
	w := newDesyncRelayWriter(rec, nil)

	n, err := w.Write(packet)
	if err != nil {
		t.Fatalf("unexpected write error: %v", err)
	}
	if n != len(packet) {
		t.Errorf("got n=%d, want %d", n, len(packet))
	}
	if len(rec.writes) != 2 {
		t.Fatalf("expected 2 writes (desync split), got %d writes", len(rec.writes))
	}

	reassembled := append(rec.writes[0], rec.writes[1]...)
	if !bytes.Equal(reassembled, packet) {
		t.Errorf("reassembled packet does not match original")
	}

	// Проверяем, что ни один из двух сегментов не содержит цельного слова googlevideo
	if bytes.Contains(rec.writes[0], []byte("googlevideo")) {
		t.Errorf("write[0] unexpectedly contains full word 'googlevideo'")
	}
	if bytes.Contains(rec.writes[1], []byte("googlevideo")) {
		t.Errorf("write[1] unexpectedly contains full word 'googlevideo'")
	}
}

func TestDesyncRelayWriterDoesNotSplitNonTarget(t *testing.T) {
	packet := craftTestClientHello("sberbank.ru")
	rec := &recordingWriter{}
	w := newDesyncRelayWriter(rec, nil)

	n, err := w.Write(packet)
	if err != nil {
		t.Fatalf("unexpected write error: %v", err)
	}
	if n != len(packet) {
		t.Errorf("got n=%d, want %d", n, len(packet))
	}
	if len(rec.writes) != 1 {
		t.Fatalf("expected 1 write for non-target, got %d", len(rec.writes))
	}
}
