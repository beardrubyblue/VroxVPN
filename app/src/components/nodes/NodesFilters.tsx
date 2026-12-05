import { Ic } from "@/design/icons";
import { NodesTabEnum } from "./filter-nodes";

const ALL_TABS: [NodesTabEnum, string][] = [
  [NodesTabEnum.All, "All"],
  [NodesTabEnum.Fastest, "Fastest"],
  [NodesTabEnum.Hysteria2, "Hysteria2"],
  [NodesTabEnum.AmneziaWG, "AmneziaWG"],
  [NodesTabEnum.WireGuard, "WireGuard"],
  [NodesTabEnum.Vless, "VLESS"],
  [NodesTabEnum.Tuic, "TUIC"],
  [NodesTabEnum.Masque, "MASQUE"],
];

interface NodesFiltersProps {
  query: string;
  onQueryChange: (query: string) => void;
  tab: NodesTabEnum;
  onTabChange: (tab: NodesTabEnum) => void;
  availableProtocols?: ReadonlySet<string>;
}

export function NodesFilters({
  query,
  onQueryChange,
  tab,
  onTabChange,
  availableProtocols,
}: NodesFiltersProps) {
  const tabs = ALL_TABS.filter(([id]) => {
    if (id === NodesTabEnum.All || id === NodesTabEnum.Fastest) return true;
    if (!availableProtocols || availableProtocols.size === 0) return true;
    return availableProtocols.has(id);
  });

  return (
    <div className="nodes-head nodes-filters">
      <label className="nodes-search">
        <span className="icon" aria-hidden="true">
          <Ic.globe s={16} />
        </span>
        <input
          value={query}
          onChange={(event) => onQueryChange(event.target.value)}
          placeholder="Search city or tag…"
          aria-label="Search nodes"
        />
      </label>
      <div className="nodes-tabs" role="tablist" aria-label="Filter nodes" data-no-swipe-back>
        {tabs.map(([id, label]) => (
          <button
            key={id}
            role="tab"
            aria-selected={tab === id}
            onClick={() => onTabChange(id)}
            className={tab === id ? "nodes-tab active" : "nodes-tab"}
          >
            {label}
          </button>
        ))}
      </div>
    </div>
  );
}
