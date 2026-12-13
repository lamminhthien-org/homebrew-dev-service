import { useCallback, useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { api } from "./api/tauri";
import type {
  ActionResponse,
  AppSnapshot,
  CatalogItem,
  ManagedService,
  ServiceAction,
  ServiceDetail,
  ServiceLogs,
} from "./types/models";
import { Sidebar, type NavTab } from "./components/Sidebar";
import { ErrorBanner } from "./components/ErrorBanner";
import { MissingManagerBanner } from "./components/MissingManagerBanner";
import { ServicesPage } from "./components/ServicesPage";
import { CatalogPage } from "./components/CatalogPage";
import { ActivityPage } from "./components/ActivityPage";
import { ServiceDetailModal } from "./components/ServiceDetailModal";
import { ServiceLogsModal } from "./components/ServiceLogsModal";

const formatTimestamp = (): string => {
  return new Date().toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
};

export default function App() {
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const [initialLoading, setInitialLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [activeTab, setActiveTab] = useState<NavTab>("services");
  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  // Activity state
  const [activityOutput, setActivityOutput] = useState("");
  const [activityTimestamp, setActivityTimestamp] = useState<string | null>(
    null,
  );
  const [activityStatus, setActivityStatus] = useState<
    "idle" | "running" | "success" | "error"
  >("idle");
  const [activityLabel, setActivityLabel] = useState<string | null>(null);

  // Remote catalog search state
  const [searching, setSearching] = useState(false);
  const [remoteQuery, setRemoteQuery] = useState<string | null>(null);
  const [remoteResults, setRemoteResults] = useState<CatalogItem[]>([]);

  // Service Detail Modal state
  const [detailModalOpen, setDetailModalOpen] = useState(false);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailData, setDetailData] = useState<ServiceDetail | null>(null);
  const [detailError, setDetailError] = useState<string | null>(null);

  // Service Logs Modal state
  const [logsModalOpen, setLogsModalOpen] = useState(false);
  const [logsLoading, setLogsLoading] = useState(false);
  const [logsTargetService, setLogsTargetService] =
    useState<ManagedService | null>(null);
  const [logsData, setLogsData] = useState<ServiceLogs | null>(null);
  const [logsError, setLogsError] = useState<string | null>(null);

  const recordActivity = useCallback(
    (
      label: string,
      output: string,
      hasError: boolean,
    ) => {
      setActivityLabel(label);
      setActivityOutput(output);
      setActivityTimestamp(formatTimestamp());
      setActivityStatus(hasError ? "error" : "success");
    },
    [],
  );

  const handleRefresh = useCallback(async () => {
    setBusy(true);
    try {
      const next = await api.refresh();
      setSnapshot(next);
      if (next.error) {
        setErrorMessage(next.error);
      } else {
        setErrorMessage(null);
      }
    } catch (err) {
      setErrorMessage(
        err instanceof Error ? err.message : "Failed to load service snapshot.",
      );
    } finally {
      setBusy(false);
      setInitialLoading(false);
    }
  }, []);

  useEffect(() => {
    void handleRefresh();
  }, [handleRefresh]);

  const runAction = useCallback(
    async (label: string, fn: () => Promise<ActionResponse>) => {
      setBusy(true);
      setActivityLabel(label);
      setActivityStatus("running");
      try {
        const res = await fn();
        setSnapshot(res.snapshot);
        const err = res.error || res.snapshot.error;
        if (err) {
          setErrorMessage(err);
        } else {
          setErrorMessage(null);
        }
        recordActivity(
          label,
          res.output || res.error || res.snapshot.message || "(Completed with no output)",
          Boolean(err),
        );
      } catch (err) {
        const msg =
          err instanceof Error ? err.message : `Operation "${label}" failed.`;
        setErrorMessage(msg);
        recordActivity(label, msg, true);
      } finally {
        setBusy(false);
      }
    },
    [recordActivity],
  );

  const handleInstallManager = useCallback(async () => {
    const managerName = snapshot?.packageManagerName ?? "Package Manager";
    const label = `Install ${managerName}`;
    setBusy(true);
    setActivityLabel(label);
    setActivityStatus("running");
    try {
      const res = await api.installPackageManager();
      if (res.error) {
        setErrorMessage(res.error);
      } else {
        setErrorMessage(null);
      }
      recordActivity(
        label,
        res.output || res.error || `Launched ${managerName} installer.`,
        Boolean(res.error),
      );
    } catch (err) {
      const msg =
        err instanceof Error
          ? err.message
          : `Failed to launch ${managerName} installer.`;
      setErrorMessage(msg);
      recordActivity(label, msg, true);
    } finally {
      setBusy(false);
    }
  }, [snapshot?.packageManagerName, recordActivity]);

  const handleServiceAction = useCallback(
    async (serviceName: string, action: ServiceAction) => {
      await runAction(`${action} ${serviceName}`, () =>
        api.performServiceAction(serviceName, action),
      );
    },
    [runAction],
  );

  const handleInstallPackage = useCallback(
    async (formula: string) => {
      await runAction(`Install ${formula}`, () => api.installPackage(formula));
    },
    [runAction],
  );

  const handleInstallCerbos = useCallback(async () => {
    await runAction("Install Cerbos", () => api.installCerbos(true));
  }, [runAction]);

  const handleStartCerbos = useCallback(
    async (policyDirectory: string) => {
      await runAction(`Start Cerbos (${policyDirectory})`, () =>
        api.startCerbos(policyDirectory, true),
      );
    },
    [runAction],
  );

  const handleStopCerbos = useCallback(async () => {
    await runAction("Stop Cerbos", () => api.stopCerbos());
  }, [runAction]);

  const handleInstallTemporal = useCallback(async () => {
    await runAction("Install Temporal CLI", () =>
      api.installPackage("temporal"),
    );
  }, [runAction]);

  const handleStartTemporal = useCallback(async () => {
    await runAction("Start Temporal Dev Server", () => api.startTemporal());
  }, [runAction]);

  const handleStopTemporal = useCallback(async () => {
    await runAction("Stop Temporal Dev Server", () => api.stopTemporal());
  }, [runAction]);

  const handleRemoteSearch = useCallback(
    async (query: string) => {
      const managerName = snapshot?.packageManagerName ?? "Packages";
      const label = `Search ${managerName}: ${query}`;
      setSearching(true);
      setActivityLabel(label);
      setActivityStatus("running");
      try {
        const res = await api.searchPackages(query);
        setRemoteQuery(query);
        setRemoteResults(res.results);
        if (res.error) {
          setErrorMessage(res.error);
        } else {
          setErrorMessage(null);
        }
        recordActivity(
          label,
          res.output ||
            res.error ||
            `Found ${res.results.length} result(s) for "${query}".`,
          Boolean(res.error),
        );
      } catch (err) {
        const msg =
          err instanceof Error ? err.message : `Search for "${query}" failed.`;
        setErrorMessage(msg);
        recordActivity(label, msg, true);
      } finally {
        setSearching(false);
      }
    },
    [snapshot?.packageManagerName, recordActivity],
  );

  const handleInspectDetails = useCallback(async (service: ManagedService) => {
    setDetailModalOpen(true);
    setDetailLoading(true);
    setDetailData(null);
    setDetailError(null);
    try {
      const detail = await api.inspectService(service.id, service.pid);
      setDetailData(detail);
    } catch (err) {
      setDetailError(
        err instanceof Error
          ? err.message
          : `Unable to inspect ${service.name}.`,
      );
    } finally {
      setDetailLoading(false);
    }
  }, []);

  const fetchLogsForService = useCallback(async (service: ManagedService) => {
    setLogsLoading(true);
    setLogsError(null);
    try {
      const logs = await api.readServiceLogs(
        service.id,
        service.logPath,
        service.errorLogPath,
      );
      setLogsData(logs);
    } catch (err) {
      setLogsError(
        err instanceof Error
          ? err.message
          : `Unable to read logs for ${service.name}.`,
      );
    } finally {
      setLogsLoading(false);
    }
  }, []);

  const handleOpenLogs = useCallback(
    async (service: ManagedService) => {
      setLogsTargetService(service);
      setLogsModalOpen(true);
      setLogsData(null);
      await fetchLogsForService(service);
    },
    [fetchLogsForService],
  );

  const handleRefreshLogs = useCallback(async () => {
    if (logsTargetService) {
      await fetchLogsForService(logsTargetService);
    }
  }, [logsTargetService, fetchLogsForService]);

  if (initialLoading && !snapshot) {
    return (
      <div className="flex h-screen w-screen items-center justify-center bg-slate-50 text-slate-600">
        <div className="flex items-center gap-2.5 text-sm font-medium">
          <RefreshCw className="h-4 w-4 animate-spin text-amber-700" />
          Loading Local Dev Services…
        </div>
      </div>
    );
  }

  if (!snapshot) {
    return (
      <div className="flex h-screen w-screen flex-col items-center justify-center gap-4 bg-slate-50 p-6">
        <ErrorBanner
          message={errorMessage ?? "Unable to load initial snapshot."}
          onDismiss={() => setErrorMessage(null)}
        />
        <button
          type="button"
          onClick={handleRefresh}
          disabled={busy}
          className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-4 py-2 text-xs font-semibold text-white shadow-2xs hover:bg-amber-700 disabled:opacity-50"
        >
          <RefreshCw className={`h-3.5 w-3.5 ${busy ? "animate-spin" : ""}`} />
          Retry
        </button>
      </div>
    );
  }

  const activeServicesCount =
    snapshot.services.filter((s) => s.running === true).length +
    (snapshot.cerbosStatus?.running === true ? 1 : 0) +
    (snapshot.temporalStatus.running ? 1 : 0);

  const totalServicesCount =
    snapshot.services.length +
    (snapshot.cerbosStatus?.installed ? 1 : 0) +
    (snapshot.temporalStatus.installed ? 1 : 0);

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-slate-50 text-slate-900">
      <Sidebar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        os={snapshot.os}
        packageManagerName={snapshot.packageManagerName}
        managerPath={snapshot.managerPath}
        prefix={snapshot.prefix}
        activeServicesCount={activeServicesCount}
        totalServicesCount={totalServicesCount}
        catalogCount={snapshot.catalog.length}
        hasActivity={activityOutput.length > 0}
        busy={busy}
        onCheckManager={handleRefresh}
      />

      <main className="flex-1 overflow-y-auto">
        <div className="mx-auto max-w-5xl space-y-4 p-6">
          {errorMessage && (
            <ErrorBanner
              message={errorMessage}
              onDismiss={() => setErrorMessage(null)}
            />
          )}

          {snapshot.managerPath === null && (
            <MissingManagerBanner
              os={snapshot.os}
              packageManagerName={snapshot.packageManagerName}
              busy={busy}
              onRefresh={handleRefresh}
              onInstall={handleInstallManager}
            />
          )}

          {activeTab === "services" && (
            <ServicesPage
              snapshot={snapshot}
              busy={busy}
              onRefresh={handleRefresh}
              onServiceAction={handleServiceAction}
              onInstallCerbos={handleInstallCerbos}
              onStartCerbos={handleStartCerbos}
              onStopCerbos={handleStopCerbos}
              onInstallTemporal={handleInstallTemporal}
              onStartTemporal={handleStartTemporal}
              onStopTemporal={handleStopTemporal}
              onInspectDetails={handleInspectDetails}
              onReadLogs={handleOpenLogs}
              onNavigateToCatalog={() => setActiveTab("catalog")}
              onError={(msg) => setErrorMessage(msg)}
            />
          )}

          {activeTab === "catalog" && (
            <CatalogPage
              snapshot={snapshot}
              busy={busy}
              searching={searching}
              remoteQuery={remoteQuery}
              remoteResults={remoteResults}
              onRemoteSearch={handleRemoteSearch}
              onClearRemoteSearch={() => {
                setRemoteQuery(null);
                setRemoteResults([]);
              }}
              onInstallPackage={handleInstallPackage}
              onInstallCerbos={handleInstallCerbos}
            />
          )}

          {activeTab === "activity" && (
            <ActivityPage
              output={activityOutput}
              lastUpdatedAt={activityTimestamp}
              lastStatus={activityStatus}
              lastActionLabel={activityLabel}
              onClear={() => {
                setActivityOutput("");
                setActivityTimestamp(null);
                setActivityStatus("idle");
                setActivityLabel(null);
              }}
            />
          )}
        </div>
      </main>

      <ServiceDetailModal
        open={detailModalOpen}
        loading={detailLoading}
        detail={detailData}
        error={detailError}
        onClose={() => setDetailModalOpen(false)}
      />

      <ServiceLogsModal
        open={logsModalOpen}
        loading={logsLoading}
        logs={logsData}
        error={logsError}
        onRefresh={handleRefreshLogs}
        onClose={() => setLogsModalOpen(false)}
      />
    </div>
  );
}
