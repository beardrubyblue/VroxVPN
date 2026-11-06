import type { PingResult, Server } from "@/types";
import { canonicalProtocol } from "@/utils/protocol";

// All / Fastest — все узлы (Fastest — по пингу); остальные — фильтр по протоколу.
export const NodesTabEnum = {
  All: "all",
  Fastest: "fast",
  Hysteria2: "hysteria2",
  AmneziaWG: "amneziawg",
  WireGuard: "wireguard",
  Vless: "vless",
  Tuic: "tuic",
  Masque: "masque",
} as const;

export type NodesTabEnum = (typeof NodesTabEnum)[keyof typeof NodesTabEnum];

// Фильтр по поиску и протоколу + сортировка по пингу для Fastest —
// применяется внутри каждой группы отдельно.
export function filterNodes(
  servers: Server[],
  pings: Record<string, PingResult>,
  query: string,
  tab: NodesTabEnum,
): Server[] {
  const needle = query.trim().toLowerCase();
  const matched = servers.filter((server) => {
    if (needle && !server.name.toLowerCase().includes(needle)) return false;
    if (tab === NodesTabEnum.All || tab === NodesTabEnum.Fastest) return true;
    return canonicalProtocol(server) === tab;
  });
  if (tab !== NodesTabEnum.Fastest) return matched;
  const latency = (server: Server) => pings[server.name]?.latency_ms ?? Infinity;
  return [...matched].sort((first, second) => latency(first) - latency(second));
}
