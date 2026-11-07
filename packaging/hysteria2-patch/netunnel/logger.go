package netunnel

import (
	"encoding/json"
	"fmt"
	"sync"
	"time"
)

// LogEntry — отдельная запись в кольцевом буфере логов.
type LogEntry struct {
	Time  string `json:"time"`
	Level string `json:"level"` // "INFO", "WARN", "ERROR", "ROUTE", "DESYNC", "DNS", "DIAL"
	Msg   string `json:"msg"`
}

const maxLogEntries = 500

type ringLogger struct {
	mu      sync.Mutex
	entries []LogEntry
	start   int
	count   int
}

var globalLogger = newRingLogger(maxLogEntries)

func newRingLogger(capacity int) *ringLogger {
	return &ringLogger{
		entries: make([]LogEntry, capacity),
	}
}

func (l *ringLogger) Add(level, msg string) {
	l.mu.Lock()
	defer l.mu.Unlock()

	entry := LogEntry{
		Time:  time.Now().Format("15:04:05"),
		Level: level,
		Msg:   msg,
	}

	cap := len(l.entries)
	if l.count < cap {
		idx := (l.start + l.count) % cap
		l.entries[idx] = entry
		l.count++
	} else {
		l.entries[l.start] = entry
		l.start = (l.start + 1) % cap
	}
}

func (l *ringLogger) GetEntries() []LogEntry {
	l.mu.Lock()
	defer l.mu.Unlock()

	result := make([]LogEntry, l.count)
	for i := 0; i < l.count; i++ {
		idx := (l.start + i) % len(l.entries)
		result[i] = l.entries[idx]
	}
	return result
}

func (l *ringLogger) Clear() {
	l.mu.Lock()
	defer l.mu.Unlock()
	l.start = 0
	l.count = 0
}

// Log добавляет сообщение в лог (доступно для вызова из Swift/Go).
func Log(level, msg string) {
	globalLogger.Add(level, msg)
}

// Logf форматирует и добавляет сообщение в лог.
func Logf(level, format string, args ...any) {
	globalLogger.Add(level, fmt.Sprintf(format, args...))
}

// GetLogs возвращает все логи в виде JSON-строки для Swift/gomobile.
func GetLogs() string {
	entries := globalLogger.GetEntries()
	data, err := json.Marshal(entries)
	if err != nil {
		return "[]"
	}
	return string(data)
}

// ClearLogs очищает кольцевой буфер логов.
func ClearLogs() {
	globalLogger.Clear()
}
