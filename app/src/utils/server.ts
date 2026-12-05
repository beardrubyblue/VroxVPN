import type { Server } from "@/types";
import { protocolLabel } from "./protocol";

/**
 * Проверяет, указывают ли два объекта Server на один и тот же узел.
 * Учитывает не только имя (которое может совпадать, например "🇩🇪 DE"
 * для Hysteria2 и "🇩🇪 DE" для AmneziaWG), но и протокол, хост и порт.
 */
export function isSameServer(a?: Server | null, b?: Server | null): boolean {
  if (!a || !b) return false;

  // Если у обоих есть raw_uri и они совпадают
  if (a.raw_uri && b.raw_uri && a.raw_uri === b.raw_uri) {
    return true;
  }

  // Если у обоих есть manual_id
  if (a.manual_id && b.manual_id && a.manual_id === b.manual_id) {
    return true;
  }

  // Имя должно совпадать
  if (a.name !== b.name) {
    return false;
  }

  // Протокол должен совпадать
  const protoA = (a.protocol || (a.wireguard ? "wireguard" : "hysteria2")).toLowerCase();
  const protoB = (b.protocol || (b.wireguard ? "wireguard" : "hysteria2")).toLowerCase();
  if (protoA !== protoB) {
    return false;
  }

  // Если хост или порт заданы — проверяем
  if (a.host && b.host && a.host !== b.host) {
    return false;
  }
  if (a.port && b.port && a.port !== b.port) {
    return false;
  }

  return true;
}

/**
 * Уникальный строковый ключ узла для хранения в настройках (last_selected_server)
 * и идентификации в меню трея.
 */
export function getServerKey(server: Server): string {
  if (server.raw_uri) {
    return server.raw_uri;
  }
  const proto = (server.protocol || (server.wireguard ? "wireguard" : "hysteria2")).toLowerCase();
  return `${proto}://${server.name}@${server.host}:${server.port}`;
}

/**
 * Человекочитаемое имя для трея с уточнением протокола при дубликатах.
 */
export function listServerDisplayNames(servers: Server[]) {
  const counts = new Map<string, number>();
  for (const server of servers) counts.set(server.name, (counts.get(server.name) ?? 0) + 1);
  const nameOf = (server: Server) => (counts.get(server.name) ?? 0) > 1
    ? `${server.name} (${protocolLabel(server)})`
    : server.name;
  return { names: servers.map(nameOf), nameOf };
}
