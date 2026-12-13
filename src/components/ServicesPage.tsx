import React from "react";
import { PackageOpen, RefreshCw, Server, UserCheck } from "lucide-react";
import type {
  AppSnapshot,
  ManagedService,
  ServiceAction,
} from "../types/models";
import { CerbosPanel } from "./CerbosPanel";
import { TemporalPanel } from "./TemporalPanel";
import { ServiceCard } from "./ServiceCard";

export interface ServicesPageProps {
  snapshot: AppSnapshot;
  busy: boolean;
  onRefresh: () => void;
  onServiceAction: (
    serviceName: string,
    action: ServiceAction,
  ) => Promise<void> | void;
  onInstallCerbos: () => Promise<void> | void;
  onStartCerbos: (policyDirectory: string) => Promise<void> | void;
  onStopCerbos: () => Promise<void> | void;
  onInstallTemporal: () => Promise<void> | void;
  onStartTemporal: () => Promise<void> | void;
  onStopTemporal: () => Promise<void> | void;
  onInspectDetails: (service: ManagedService) => void;
  onReadLogs: (service: ManagedService) => void;
  onNavigateToCatalog: () => void;
  onError: (message: string) => void;
}

export const ServicesPage: React.FC<ServicesPageProps> = ({
  snapshot,
  busy,
  onRefresh,
  onServiceAction,
  onInstallCerbos,
  onStartCerbos,
  onStopCerbos,
  onInstallTemporal,
  onStartTemporal,
  onStopTemporal,
  onInspectDetails,
  onReadLogs,
  onNavigateToCatalog,
  onError,
}) => {
  const managerDetected = snapshot.managerPath !== null;

  return (
    <div className="space-y-5">
      {/* Page Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-bold tracking-tight text-slate-900">
            Services
          </h2>
          <p className="text-xs text-slate-500">
            {snapshot.message ||
              `Manage local development services installed via ${snapshot.packageManagerName}.`}
          </p>
        </div>

        <button
          type="button"
          onClick={onRefresh}
          disabled={busy}
          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 shadow-2xs hover:bg-slate-50 disabled:opacity-50"
        >
          <RefreshCw className={`h-3.5 w-3.5 ${busy ? "animate-spin" : ""}`} />
          Refresh
        </button>
      </div>

      {/* Current User Scope Info Card */}
      <div className="flex items-start gap-3 rounded-xl border border-slate-200 bg-slate-50/90 p-3.5">
        <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-amber-100/80 text-amber-800">
          <UserCheck className="h-4 w-4" />
        </div>
        <div className="text-xs leading-relaxed text-slate-600">
          <span className="font-semibold text-slate-900">
            Current user scope:
          </span>{" "}
          This dashboard manages user-space services only — it never modifies
          root or system-wide daemons. Login-start settings control automatic
          registration for your current user login session.
        </div>
      </div>

      {/* Dedicated Runtime Panels: Cerbos & Temporal */}
      <div className="space-y-3.5">
        <CerbosPanel
          os={snapshot.os}
          packageManagerName={snapshot.packageManagerName}
          managerDetected={managerDetected}
          cerbosStatus={snapshot.cerbosStatus}
          busy={busy}
          onInstallCerbos={onInstallCerbos}
          onStartCerbos={onStartCerbos}
          onStopCerbos={onStopCerbos}
        />

        <TemporalPanel
          managerDetected={managerDetected}
          temporalStatus={snapshot.temporalStatus}
          busy={busy}
          onInstallTemporal={onInstallTemporal}
          onStartTemporal={onStartTemporal}
          onStopTemporal={onStopTemporal}
          onError={onError}
        />
      </div>

      {/* Managed Services List */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-slate-500">
            <Server className="h-3.5 w-3.5" />
            {snapshot.packageManagerName} Managed Services (
            {snapshot.services.length})
          </h3>
        </div>

        {snapshot.services.length === 0 ? (
          <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-300 bg-white px-6 py-10 text-center">
            <PackageOpen className="h-8 w-8 text-slate-400" />
            <h4 className="mt-2.5 text-sm font-semibold text-slate-800">
              No managed services found
            </h4>
            <p className="mt-1 max-w-sm text-xs text-slate-500">
              {managerDetected
                ? `No ${snapshot.packageManagerName} background services are currently installed for your user account.`
                : `Install or detect ${snapshot.packageManagerName} first to discover local services.`}
            </p>
            <button
              type="button"
              onClick={onNavigateToCatalog}
              className="mt-4 rounded-lg bg-amber-600 px-3.5 py-1.5 text-xs font-medium text-white shadow-2xs hover:bg-amber-700"
            >
              Browse Catalog
            </button>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-3">
            {snapshot.services.map((service) => (
              <ServiceCard
                key={service.id}
                service={service}
                packageManagerName={snapshot.packageManagerName}
                busy={busy}
                onAction={onServiceAction}
                onInspectDetails={onInspectDetails}
                onReadLogs={onReadLogs}
              />
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
