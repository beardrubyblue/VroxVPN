package netunnel

import (
	"encoding/json"
	"testing"
)

func TestLoggerRingBuffer(t *testing.T) {
	ClearLogs()

	Log("INFO", "first message")
	Logf("ROUTE", "routed %s to %s", "1.2.3.4", "direct")
	Log("DESYNC", "split SNI at pos 37")

	jsonStr := GetLogs()
	var entries []LogEntry
	if err := json.Unmarshal([]byte(jsonStr), &entries); err != nil {
		t.Fatalf("failed to unmarshal logs: %v", err)
	}

	if len(entries) != 3 {
		t.Fatalf("expected 3 entries, got %d", len(entries))
	}

	if entries[0].Level != "INFO" || entries[0].Msg != "first message" {
		t.Errorf("unexpected entry 0: %+v", entries[0])
	}
	if entries[1].Level != "ROUTE" || entries[1].Msg != "routed 1.2.3.4 to direct" {
		t.Errorf("unexpected entry 1: %+v", entries[1])
	}
	if entries[2].Level != "DESYNC" || entries[2].Msg != "split SNI at pos 37" {
		t.Errorf("unexpected entry 2: %+v", entries[2])
	}

	ClearLogs()
	if GetLogs() != "[]" {
		t.Errorf("expected empty array after clear, got %s", GetLogs())
	}
}
