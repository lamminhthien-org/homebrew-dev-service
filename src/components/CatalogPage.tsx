import React, { useMemo, useState } from "react";
import {
  AlertTriangle,
  Download,
  Package,
  Search,
  ShieldCheck,
  X,
} from "lucide-react";
import type { AppSnapshot, CatalogItem } from "../types/models";
import { ConfirmDialog } from "./ConfirmDialog";

export interface CatalogPageProps {
  snapshot: AppSnapshot;
  busy: boolean;
  searching: boolean;
  remoteQuery: string | null;
  remoteResults: CatalogItem[];
  onRemoteSearch: (query: string) => Promise<void> | void;
  onClearRemoteSearch: () => void;
  onInstallPackage: (formula: string) => Promise<void> | void;
  onInstallCerbos: () => Promise<void> | void;
}

const isCerbosItem = (item: CatalogItem): boolean => {
  const id = item.id.toLowerCase();
  const formula = item.formula.toLowerCase();
  return (
    id === "cerbos" ||
    formula === "cerbos" ||
    formula.endsWith("/cerbos") ||
    id.endsWith("/cerbos")
  );
};

export const CatalogPage: React.FC<CatalogPageProps> = ({
  snapshot,
  busy,
  searching,
  remoteQuery,
  remoteResults,
  onRemoteSearch,
  onClearRemoteSearch,
  onInstallPackage,
  onInstallCerbos,
}) => {
  const [query, setQuery] = useState("");
  const [confirmCerbosOpen, setConfirmCerbosOpen] = useState(false);

  const managerDetected = snapshot.managerPath !== null;
  const trimmedQuery = query.trim();
  const canRemoteSearch = managerDetected && trimmedQuery.length >= 2 && !busy && !searching;

  const filteredSuggested = useMemo(() => {
    if (!trimmedQuery) return snapshot.catalog;
    const lower = trimmedQuery.toLowerCase();
    return snapshot.catalog.filter(
      (item) =>
        item.name.toLowerCase().includes(lower) ||
        item.formula.toLowerCase().includes(lower) ||
        item.description.toLowerCase().includes(lower) ||
        item.id.toLowerCase().includes(lower),
    );
  }, [snapshot.catalog, trimmedQuery]);

  const installedServiceIds = useMemo(() => {
    const set = new Set<string>();
    for (const s of snapshot.services) {
      set.add(s.id.toLowerCase());
      set.add(s.name.toLowerCase());
    }
    if (snapshot.cerbosStatus?.installed) {
      set.add("cerbos");
      set.add("cerbos/tap/cerbos");
    }
    if (snapshot.temporalStatus.installed) {
      set.add("temporal");
    }
    return set;
  }, [snapshot.services, snapshot.cerbosStatus, snapshot.temporalStatus]);

  const handleSearchSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (canRemoteSearch) {
      onRemoteSearch(trimmedQuery);
    }
  };

  const thirdPartyTrustDescription =
    snapshot.os === "windows"
      ? `Installing Cerbos uses a third-party Scoop bucket via ${snapshot.packageManagerName}. Only proceed if you trust the upstream Cerbos distribution.`
      : `Installing Cerbos trusts and taps the official third-party source (cerbos/tap) via ${snapshot.packageManagerName}. Only proceed if you trust this third-party repository.`;

  const renderCatalogCard = (item: CatalogItem, isRemote = false) => {
    const cerbos = isCerbosItem(item);
    const alreadyInstalled =
      installedServiceIds.has(item.id.toLowerCase()) ||
      installedServiceIds.has(item.formula.toLowerCase());

    return (
      <article
        key={`${isRemote ? "remote" : "suggested"}-${item.id}-${item.formula}`}
        className="flex flex-col justify-between rounded-xl border border-slate-200 bg-white p-4 shadow-2xs"
      >
        <div className="space-y-2">
          <div className="flex flex-wrap items-start justify-between gap-2">
            <div className="space-y-0.5">
              <h4 className="text-sm font-semibold text-slate-900">
                {item.name}
              </h4>
              <code className="selectable inline-block rounded bg-slate-100 px-1.5 py-0.5 font-mono text-xs text-slate-600">
                {item.formula}
              </code>
            </div>

            {alreadyInstalled && (
              <span className="rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700 ring-1 ring-emerald-200">
                Installed
              </span>
            )}
          </div>

          {item.description && (
            <p className="text-xs leading-relaxed text-slate-600">
              {item.description}
            </p>
          )}

          {item.note && (
            <div className="flex items-start gap-1.5 rounded-lg border border-amber-200/80 bg-amber-50/70 px-2.5 py-1.5 text-[11px] text-amber-900">
              <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-700" />
              <span>{item.note}</span>
            </div>
          )}
        </div>

        <div className="mt-4 flex items-center justify-end border-t border-slate-100 pt-3">
          {cerbos ? (
            <button
              type="button"
              onClick={() => setConfirmCerbosOpen(true)}
              disabled={busy || !managerDetected}
              className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-medium text-white shadow-2xs hover:bg-amber-700 disabled:opacity-50"
            >
              <ShieldCheck className="h-3.5 w-3.5" />
              Review &amp; Install
            </button>
          ) : (
            <button
              type="button"
              onClick={() => onInstallPackage(item.formula)}
              disabled={busy || !managerDetected}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
            >
              <Download className="h-3.5 w-3.5 text-amber-700" />
              Install
            </button>
          )}
        </div>
      </article>
    );
  };

  return (
    <div className="space-y-5">
      {/* Header */}
      <div>
        <h2 className="text-lg font-bold tracking-tight text-slate-900">
          Catalog
        </h2>
        <p className="text-xs text-slate-500">
          Discover common local development databases, brokers, and tools, or
          search {snapshot.packageManagerName} packages directly.
        </p>
      </div>

      {/* Search Form */}
      <form
        onSubmit={handleSearchSubmit}
        className="flex flex-col gap-2 sm:flex-row sm:items-center"
      >
        <div className="relative flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-slate-400" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={`Filter catalog or search ${snapshot.packageManagerName} packages…`}
            aria-label={`Filter catalog or search ${snapshot.packageManagerName}`}
            className="w-full rounded-xl border border-slate-300 bg-white py-2 pr-8 pl-9 text-sm text-slate-900 placeholder:text-slate-400 focus:border-amber-500 focus:outline-none focus:ring-2 focus:ring-amber-500/20"
          />
          {query && (
            <button
              type="button"
              onClick={() => {
                setQuery("");
                onClearRemoteSearch();
              }}
              aria-label="Clear search query"
              className="absolute top-1/2 right-2.5 -translate-y-1/2 rounded p-0.5 text-slate-400 hover:bg-slate-100 hover:text-slate-600"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>

        <button
          type="submit"
          disabled={!canRemoteSearch}
          className="inline-flex shrink-0 items-center justify-center gap-1.5 rounded-xl bg-amber-600 px-4 py-2 text-xs font-semibold text-white shadow-2xs hover:bg-amber-700 disabled:opacity-50"
        >
          <Search className="h-3.5 w-3.5" />
          {searching
            ? "Searching…"
            : `Search ${snapshot.packageManagerName}`}
        </button>
      </form>

      {/* Remote Search Results Section */}
      {remoteQuery !== null && (
        <section className="space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h3 className="text-sm font-semibold text-slate-900">
              {snapshot.packageManagerName} results for “{remoteQuery}” (
              {remoteResults.length})
            </h3>
            <button
              type="button"
              onClick={onClearRemoteSearch}
              className="text-xs font-medium text-slate-500 hover:text-slate-800 hover:underline"
            >
              Clear results
            </button>
          </div>

          <div className="flex items-start gap-2 rounded-xl border border-amber-200 bg-amber-50/80 px-3.5 py-2.5 text-xs text-amber-950">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-700" />
            <span>
              Not every {snapshot.packageManagerName} package provides a
              background service. Installing a CLI-only formula or manifest will
              not add an entry to the Services list.
            </span>
          </div>

          {remoteResults.length === 0 ? (
            <div className="rounded-xl border border-dashed border-slate-300 bg-white px-4 py-6 text-center text-xs text-slate-500">
              No {snapshot.packageManagerName} packages matched “{remoteQuery}”.
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
              {remoteResults.map((item) => renderCatalogCard(item, true))}
            </div>
          )}
        </section>
      )}

      {/* Suggested Packages Section */}
      <section className="space-y-3">
        <h3 className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-slate-500">
          <Package className="h-3.5 w-3.5" />
          Suggested Packages ({filteredSuggested.length})
        </h3>

        {filteredSuggested.length === 0 ? (
          <div className="rounded-xl border border-dashed border-slate-300 bg-white px-4 py-8 text-center text-xs text-slate-500">
            No suggested catalog items match “{trimmedQuery}”. Use{" "}
            <strong>Search {snapshot.packageManagerName}</strong> above to query
            remote packages.
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
            {filteredSuggested.map((item) => renderCatalogCard(item, false))}
          </div>
        )}
      </section>

      {/* Cerbos Third-Party Source Confirmation */}
      <ConfirmDialog
        open={confirmCerbosOpen}
        title="Trust Third-Party Source & Install Cerbos?"
        description={thirdPartyTrustDescription}
        details={
          snapshot.os === "windows"
            ? "scoop bucket / cerbos"
            : "cerbos/tap/cerbos"
        }
        confirmLabel="Trust & Install Cerbos"
        variant="warning"
        busy={busy}
        onCancel={() => setConfirmCerbosOpen(false)}
        onConfirm={() => {
          setConfirmCerbosOpen(false);
          onInstallCerbos();
        }}
      />
    </div>
  );
};
