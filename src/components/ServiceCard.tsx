import React, { useState } from "react";
import {
  FileText,
  Info,
  Play,
  Power,
  RotateCw,
  Square,
  Trash2,
} from "lucide-react";
import type { ManagedService, ServiceAction } from "../types/models";
import { ConfirmDialog } from "./ConfirmDialog";

export interface ServiceCardProps {
  service: ManagedService;
  packageManagerName: string;
  busy: boolean;
  onAction: (serviceName: string, action: ServiceAction) => Promise<void> | void;
  onInspectDetails: (service: ManagedService) => void;
  onReadLogs: (service: ManagedService) => void;
}

interface PendingConfirm {
  action: ServiceAction;
  title: string;
  description: string;
  confirmLabel: string;
  variant: "default" | "warning" | "destructive";
}

export const ServiceCard: React.FC<ServiceCardProps> = ({
  service,
  packageManagerName,
  busy,
  onAction,
  onInspectDetails,
  onReadLogs,
}) => {
  const [pendingConfirm, setPendingConfirm] = useState<PendingConfirm | null>(
    null,
  );

  const isCerbos =
    service.id.toLowerCase() === "cerbos" ||
    service.name.toLowerCase() === "cerbos";

  const runtimeLabel =
    service.running === true
      ? "Process detected"
      : service.running === false
        ? "Stopped"
        : "Runtime unknown";

  const runtimeBadgeClass =
    service.running === true
      ? "bg-emerald-50 text-emerald-700 ring-emerald-200"
      : service.running === false
        ? "bg-slate-100 text-slate-600 ring-slate-200"
        : "bg-amber-50 text-amber-800 ring-amber-200";

  const registrationLabel =
    service.registered === true
      ? "Registered"
      : service.registered === false
        ? "Not registered"
        : "Registration unknown";

  const registrationBadgeClass =
    service.registered === true
      ? "bg-blue-50 text-blue-700 ring-blue-200"
      : service.registered === false
        ? "bg-slate-100 text-slate-600 ring-slate-200"
        : "bg-amber-50 text-amber-800 ring-amber-200";

  const loginStartDescription =
    service.registered === true
      ? "Starts automatically at login"
      : service.registered === false
        ? "Does not start automatically at login"
        : "Login-start status unknown";

  const isDisableLoginAction = service.registered === true;
  const loginToggleLabel = isDisableLoginAction
    ? "Disable Login Start"
    : "Enable Login Start";

  const loginToggleDisabled =
    busy ||
    isCerbos ||
    service.registered === null ||
    (isDisableLoginAction && service.running === null);

  const openConfirmForAction = (action: ServiceAction) => {
    switch (action) {
      case "run":
        setPendingConfirm({
          action: "run",
          title: `Run ${service.name} Now?`,
          description: `Starts ${service.name} for the current user session without registering it to start automatically at login.`,
          confirmLabel: "Run Service",
          variant: "default",
        });
        break;
      case "start":
        setPendingConfirm({
          action: "start",
          title: `Start ${service.name} & Register at Login?`,
          description: `Starts ${service.name} now and registers it for the current user so it starts automatically whenever you log in.`,
          confirmLabel: "Start & Register",
          variant: "warning",
        });
        break;
      case "restart":
        setPendingConfirm({
          action: "restart",
          title: `Restart ${service.name} & Register at Login?`,
          description: `Restarts ${service.name} immediately and registers it to start automatically at user login.`,
          confirmLabel: "Restart Service",
          variant: "warning",
        });
        break;
      case "uninstall":
        setPendingConfirm({
          action: "uninstall",
          title: `Uninstall ${service.name}?`,
          description: `Stops ${service.name} and uninstalls the ${packageManagerName} package (${service.id}). Existing data directories, logs, and configuration files may remain on disk.`,
          confirmLabel: "Uninstall Package",
          variant: "destructive",
        });
        break;
      case "enableAtLogin":
        setPendingConfirm({
          action: "enableAtLogin",
          title: `Enable Login Start for ${service.name}?`,
          description: `Restarts and registers ${service.name} so it starts automatically when the current user logs in.`,
          confirmLabel: "Enable Login Start",
          variant: "warning",
        });
        break;
      case "disableAtLogin":
        setPendingConfirm({
          action: "disableAtLogin",
          title: `Disable Login Start for ${service.name}?`,
          description: `Unregisters ${service.name} from starting at login. If it is currently running, ${packageManagerName} will stop and rerun it without login registration (a failed rerun can leave the service stopped).`,
          confirmLabel: "Disable Login Start",
          variant: "warning",
        });
        break;
      case "stop":
        onAction(service.id, "stop");
        break;
    }
  };

  return (
    <article className="rounded-xl border border-slate-200 bg-white p-4 shadow-2xs transition-shadow hover:shadow-xs">
      {/* Header Row */}
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex flex-wrap items-baseline gap-2">
          <h4 className="text-sm font-semibold text-slate-900">
            {service.name}
          </h4>
          <code className="selectable rounded bg-slate-100 px-1.5 py-0.5 font-mono text-xs text-slate-600">
            {service.id}
          </code>
        </div>

        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => onReadLogs(service)}
            className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium text-amber-800 hover:bg-amber-50"
          >
            <FileText className="h-3.5 w-3.5" />
            Logs
          </button>
          <button
            type="button"
            onClick={() => onInspectDetails(service)}
            className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium text-slate-700 hover:bg-slate-100"
          >
            <Info className="h-3.5 w-3.5" />
            Details
          </button>
        </div>
      </div>

      {/* Status Badges Row */}
      <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
        <span
          className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ring-1 ${runtimeBadgeClass}`}
        >
          {runtimeLabel}
        </span>

        <span
          className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ring-1 ${registrationBadgeClass}`}
        >
          {registrationLabel}
        </span>

        {service.pid !== null && (
          <span className="selectable inline-flex items-center rounded-full bg-slate-100 px-2 py-0.5 font-mono text-[11px] font-medium text-slate-700 ring-1 ring-slate-200">
            PID {service.pid}
          </span>
        )}

        {service.user && (
          <span className="selectable inline-flex items-center rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-700 ring-1 ring-slate-200">
            User: {service.user}
          </span>
        )}
      </div>

      {/* Cerbos dedicated panel notice if Cerbos appears in generic service list */}
      {isCerbos && (
        <div className="mt-3 rounded-lg border border-amber-200 bg-amber-50/70 px-3 py-2 text-xs text-amber-900">
          Cerbos requires a policy directory and network exposure review. Use
          the dedicated <strong>Cerbos Policy Engine</strong> panel above to
          start or stop Cerbos.
        </div>
      )}

      {/* Lifecycle Action Buttons */}
      <div className="mt-3.5 flex flex-wrap items-center gap-2">
        <button
          type="button"
          onClick={() => openConfirmForAction("run")}
          disabled={busy || isCerbos}
          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
        >
          <Play className="h-3.5 w-3.5 text-emerald-600" />
          Run
        </button>

        <button
          type="button"
          onClick={() => openConfirmForAction("start")}
          disabled={busy || isCerbos}
          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
        >
          <Power className="h-3.5 w-3.5 text-blue-600" />
          Start
        </button>

        <button
          type="button"
          onClick={() => openConfirmForAction("stop")}
          disabled={busy || isCerbos}
          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
        >
          <Square className="h-3.5 w-3.5 text-slate-600" />
          Stop
        </button>

        <button
          type="button"
          onClick={() => openConfirmForAction("restart")}
          disabled={busy || isCerbos}
          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
        >
          <RotateCw className="h-3.5 w-3.5 text-amber-600" />
          Restart
        </button>

        <button
          type="button"
          onClick={() => openConfirmForAction("uninstall")}
          disabled={busy || isCerbos}
          className="inline-flex items-center gap-1.5 rounded-lg border border-red-200 bg-red-50/70 px-2.5 py-1.5 text-xs font-medium text-red-700 hover:bg-red-100 disabled:opacity-50"
        >
          <Trash2 className="h-3.5 w-3.5" />
          Uninstall
        </button>
      </div>

      {/* Login-Start Row */}
      <div className="mt-3.5 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-100 bg-slate-50/80 px-3 py-2">
        <span className="text-xs font-medium text-slate-700">
          {loginStartDescription}
        </span>

        <button
          type="button"
          onClick={() =>
            openConfirmForAction(
              isDisableLoginAction ? "disableAtLogin" : "enableAtLogin",
            )
          }
          disabled={loginToggleDisabled}
          className="rounded-md border border-slate-300 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
        >
          {loginToggleLabel}
        </button>
      </div>

      {/* Package Manager Status Line & Readiness Disclaimer */}
      <div className="mt-3 flex flex-col gap-1 border-t border-slate-100 pt-2.5 text-[11px] text-slate-500 sm:flex-row sm:items-center sm:justify-between">
        <span className="selectable">
          {packageManagerName} status:{" "}
          <code className="font-mono text-slate-700">{service.status}</code>
        </span>
        <span>
          A detected process does not confirm the service is ready to accept
          requests.
        </span>
      </div>

      {/* Tailored Confirmation Dialog */}
      <ConfirmDialog
        open={pendingConfirm !== null}
        title={pendingConfirm?.title ?? ""}
        description={pendingConfirm?.description ?? ""}
        details={service.id}
        confirmLabel={pendingConfirm?.confirmLabel ?? "Confirm"}
        variant={pendingConfirm?.variant ?? "default"}
        busy={busy}
        onCancel={() => setPendingConfirm(null)}
        onConfirm={() => {
          const action = pendingConfirm?.action;
          setPendingConfirm(null);
          if (action) {
            onAction(service.id, action);
          }
        }}
      />
    </article>
  );
};
