import React from "react";
import {
  Activity,
  CheckCircle2,
  Coffee,
  Package,
  RefreshCw,
  Server,
  XCircle,
} from "lucide-react";
import type { OsPlatform } from "../types/models";

export type NavTab = "services" | "catalog" | "activity";

export interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  os: OsPlatform;
  packageManagerName: string;
  managerPath: string | null;
  prefix: string | null;
  activeServicesCount: number;
  totalServicesCount: number;
  catalogCount: number;
  hasActivity: boolean;
  busy: boolean;
  onCheckManager: () => void;
}

const formatOsLabel = (os: OsPlatform): string => {
  switch (os) {
    case "macos":
      return "macOS";
    case "linux":
      return "Linux";
    case "windows":
      return "Windows";
  }
};

export const Sidebar: React.FC<SidebarProps> = ({
  activeTab,
  onSelectTab,
  os,
  packageManagerName,
  managerPath,
  prefix,
  activeServicesCount,
  totalServicesCount,
  catalogCount,
  hasActivity,
  busy,
  onCheckManager,
}) => {
  const navItems: Array<{
    id: NavTab;
    label: string;
    icon: React.ComponentType<{ className?: string }>;
    badge?: string;
    dot?: boolean;
  }> = [
    {
      id: "services",
      label: "Services",
      icon: Server,
      badge: `${activeServicesCount}/${totalServicesCount}`,
    },
    {
      id: "catalog",
      label: "Catalog",
      icon: Package,
      badge: `${catalogCount}`,
    },
    {
      id: "activity",
      label: "Activity",
      icon: Activity,
      dot: hasActivity,
    },
  ];

  return (
    <aside className="flex w-[235px] shrink-0 flex-col justify-between border-r border-slate-200/90 bg-slate-100/80 p-3.5">
      <div className="space-y-5">
        {/* Brand Header */}
        <div className="flex items-center gap-3 px-1.5 pt-1">
          <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-amber-600 to-amber-900 text-amber-50 shadow-sm">
            <Coffee className="h-5 w-5" />
          </div>
          <div className="min-w-0">
            <h1 className="truncate text-sm font-bold tracking-tight text-slate-900">
              Local Dev Services
            </h1>
            <div className="mt-0.5 inline-flex items-center rounded-md bg-amber-100/80 px-1.5 py-0.5 text-[11px] font-medium text-amber-900">
              {formatOsLabel(os)} • {packageManagerName}
            </div>
          </div>
        </div>

        {/* Navigation Tabs */}
        <nav aria-label="Main navigation" className="space-y-1">
          {navItems.map((item) => {
            const Icon = item.icon;
            const isActive = activeTab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => onSelectTab(item.id)}
                aria-current={isActive ? "page" : undefined}
                className={`flex w-full items-center justify-between rounded-lg px-3 py-2 text-left text-sm font-medium transition-colors ${
                  isActive
                    ? "bg-white text-slate-900 shadow-2xs ring-1 ring-slate-200/80"
                    : "text-slate-600 hover:bg-slate-200/60 hover:text-slate-900"
                }`}
              >
                <span className="flex items-center gap-2.5">
                  <Icon
                    className={`h-4 w-4 ${
                      isActive ? "text-amber-700" : "text-slate-500"
                    }`}
                  />
                  {item.label}
                </span>

                {item.badge !== undefined && (
                  <span
                    className={`rounded-full px-2 py-0.5 text-[11px] font-semibold ${
                      isActive
                        ? "bg-amber-100 text-amber-900"
                        : "bg-slate-200/80 text-slate-600"
                    }`}
                  >
                    {item.badge}
                  </span>
                )}

                {item.dot && (
                  <span
                    aria-label="Recent activity available"
                    className="h-2 w-2 rounded-full bg-amber-600"
                  />
                )}
              </button>
            );
          })}
        </nav>
      </div>

      {/* Bottom Package Manager Status Card */}
      <div className="rounded-xl border border-slate-200/90 bg-white p-3 shadow-2xs">
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-semibold text-slate-800">
            {packageManagerName}
          </span>
          {managerPath ? (
            <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700 ring-1 ring-emerald-200">
              <CheckCircle2 className="h-3 w-3" />
              Detected
            </span>
          ) : (
            <span className="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2 py-0.5 text-[10px] font-semibold text-amber-800 ring-1 ring-amber-200">
              <XCircle className="h-3 w-3" />
              Missing
            </span>
          )}
        </div>

        {managerPath ? (
          <div className="mt-2 space-y-1">
            <code
              title={managerPath}
              className="selectable block break-all rounded-md bg-slate-50 px-2 py-1 font-mono text-[11px] text-slate-700 ring-1 ring-slate-200/70"
            >
              {managerPath}
            </code>
            {prefix && (
              <div className="truncate text-[10px] text-slate-500">
                Prefix:{" "}
                <span className="selectable font-mono text-slate-600">
                  {prefix}
                </span>
              </div>
            )}
          </div>
        ) : (
          <div className="mt-2 flex items-center justify-between">
            <span className="text-[11px] text-slate-500">Not found in PATH</span>
            <button
              type="button"
              onClick={onCheckManager}
              disabled={busy}
              className="inline-flex items-center gap-1 text-[11px] font-semibold text-amber-700 hover:text-amber-900 hover:underline disabled:opacity-50"
            >
              <RefreshCw
                className={`h-3 w-3 ${busy ? "animate-spin" : ""}`}
              />
              Check again
            </button>
          </div>
        )}
      </div>
    </aside>
  );
};
