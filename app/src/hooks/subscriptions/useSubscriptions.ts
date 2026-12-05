import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { subscriptionNameFromUrl } from "@/utils/format";
import type { PingResult, Server, Subscription, SubscriptionMeta } from "@/types";
import {
  cachedSubscription,
  emptySubscription,
  fetchSubscription,
  loadCache,
  persistMetas,
  toMetas,
} from "./subscription-store";

type TPushToast = (text: string, kind?: "error" | "info", detail?: string) => void;

export function useSubscriptions(pushToast: TPushToast) {
  const [subscriptions, setSubscriptions] = useState<Subscription[]>([]);
  // актуальная копия для вычисления списка метаданных при сохранении и
  // проверки дублей — subscriptions меняется на каждый пинг/обновление
  const subscriptionsRef = useRef<Subscription[]>([]);
  useEffect(() => {
    subscriptionsRef.current = subscriptions;
  }, [subscriptions]);

  function patch(url: string, changes: Partial<Subscription>) {
    setSubscriptions((prev) => prev.map((sub) => (sub.url === url ? { ...sub, ...changes } : sub)));
  }

  // После редизайна (bf782fe) пинг никто не вызывал — у всех серверов
  // стоял прочерк, сортировка Fastest ничего не делала. Теперь пингуем
  // после каждой загрузки подписки.
  async function ping(url: string, servers: Server[]) {
    patch(url, { pinging: true });
    try {
      const results = await invoke<PingResult[]>("ping_servers", { servers });
      patch(url, { pings: Object.fromEntries(results.map((result) => [result.name, result])), pinging: false });
    } catch {
      patch(url, { pinging: false });
    }
  }

  // Загрузка/обновление одной подписки. При ошибке прежний список
  // серверов остаётся — сервер подписки, недоступный минуту, не должен
  // вычищать рабочие серверы (группа подсвечивается красным). null —
  // загрузка не удалась.
  async function refresh(url: string): Promise<Server[] | null> {
    patch(url, { refreshing: true });
    try {
      const fetched = await fetchSubscription(url);
      patch(url, { ...fetched, refreshing: false, error: "" });
      ping(url, fetched.servers);
      return fetched.servers;
    } catch (err) {
      patch(url, { refreshing: false, error: String(err) });
      return null;
    }
  }

  async function refreshAll() {
    await Promise.all(subscriptionsRef.current.map((sub) => refresh(sub.url)));
  }

  // Пока сеть обновляет группы, сохранённый узел уже доступен из кеша.
  async function loadFromMetas(metas: SubscriptionMeta[], onServers: (servers: Server[]) => void) {
    if (metas.length === 0) return;
    const cache = await loadCache();
    const groups = metas.map((meta) => cache[meta.url] ? cachedSubscription(meta, cache[meta.url]) : emptySubscription(meta));
    setSubscriptions(groups);
    onServers(groups.flatMap((group) => group.servers));
    for (const group of groups) {
      void refresh(group.url).then((fetched) => {
        if (fetched) onServers(fetched);
        else if (group.servers.length > 0) void ping(group.url, group.servers);
      });
    }
  }

  async function addFromUrl(url: string): Promise<boolean> {
    if (subscriptionsRef.current.some((sub) => sub.url === url)) {
      pushToast("This subscription is already added", "error");
      return false;
    }
    try {
      const fetched = await fetchSubscription(url);
      const added: Subscription = {
        ...emptySubscription({ url, name: subscriptionNameFromUrl(url) }),
        ...fetched,
        refreshing: false,
      };
      setSubscriptions((prev) => [...prev, added]);
      await persistMetas([...toMetas(subscriptionsRef.current), { url, name: added.name }]);
      pushToast("Subscription added", "info", `${added.name} · ${added.servers.length} servers`);
      ping(url, added.servers);
      return true;
    } catch (err) {
      pushToast(String(err), "error");
      return false;
    }
  }

  async function rename(url: string, name: string) {
    patch(url, { name });
    await persistMetas(toMetas(subscriptionsRef.current).map((meta) => (meta.url === url ? { ...meta, name } : meta)));
  }

  async function remove(url: string) {
    setSubscriptions((prev) => prev.filter((sub) => sub.url !== url));
    invoke("forget_subscription", { url }).catch(() => {});
    await persistMetas(toMetas(subscriptionsRef.current).filter((meta) => meta.url !== url));
  }

  return { subscriptions, loadFromMetas, addFromUrl, refresh, refreshAll, rename, remove };
}
