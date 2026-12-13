import React, { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  FolderOpen,
  Globe,
  Play,
  Shield,
  ShieldCheck,
  Square,
  X,
} from "lucide-react";
import type { CerbosStatus, OsPlatform } from "../types/models";
import { ConfirmDialog } from "./ConfirmDialog";

export interface CerbosPanelProps {
  os: OsPlatform;
  packageManagerName: string;
  managerDetected: boolean;
  cerbosStatus: CerbosStatus | null;
  busy: boolean;
  onInstallCerbos: () => Promise<void> | void;
  onStartCerbos: (policyDirectory: string) => Promise<void> | void;
  onStopCerbos: () => Promise<void> | void;
}

export const CerbosPanel: React.FC<CerbosPanelProps> = ({
  os,
  packageManagerName,
  managerDetected,
  cerbosStatus,
  busy,
  onInstallCerbos,
  onStartCerbos,
  onStopCerbos,
}) => {
  const [confirmInstallOpen, setConfirmInstallOpen] = useState(false);
  const [confirmStopOpen, setConfirmStopOpen] = useState(false);
  const [pendingPolicyDir, setPendingPolicyDir] = useState<string | null>(null);
  const [manualPathModalOpen, setManualPathModalOpen] = useState(false);
  const [manualPathInput, setManualPathInput] = useState("");

  const status: CerbosStatus = cerbosStatus ?? {
    installed: false,
    registered: false,
    running: false,
    loginEnabled: false,
    detail: "Cerbos status has not been loaded yet.",
  };

  const runtimeLabel =
    status.running === true
      ? "Process detected"
      : status.running === false
        ? "Stopped"
        : "Runtime unknown";

  const runtimeBadgeClass =
    status.running === true
      ? "bg-emerald-50 text-emerald-700 ring-emerald-200"
      : status.running === false
        ? "bg-slate-100 text-slate-600 ring-slate-200"
        : "bg-amber-50 text-amber-800 ring-amber-200";

  const registrationLabel =
    status.registered === true
      ? "Registered"
      : status.registered === false
        ? "Not registered"
        : "Registration unknown";

  const registrationBadgeClass =
    status.registered === true
      ? "bg-blue-50 text-blue-700 ring-blue-200"
      : status.registered === false
        ? "bg-slate-100 text-slate-600 ring-slate-200"
        : "bg-amber-50 text-amber-800 ring-amber-200";

  const thirdPartyTrustDescription =
    os === "windows"
      ? `Installing Cerbos uses a third-party Scoop bucket via ${packageManagerName}. Only proceed if you trust the upstream Cerbos distribution.`
      : `Installing Cerbos trusts and taps the official third-party source (cerbos/tap) via ${packageManagerName}. Only proceed if you trust this third-party repository.`;

  const handlePickPolicyDirectory = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: "Select Cerbos Policy Directory",
      });

      if (typeof selected === "string" && selected.trim().length > 0) {
        setPendingPolicyDir(selected.trim());
        return;
      }

      if (Array.isArray(selected) && selected.length > 0 && selected[0]) {
        setPendingPolicyDir(String(selected[0]).trim());
        return;
      }

      // If null (cancelled or running in plain browser without native dialog), offer manual path entry
      if (selected === null || selected === undefined) {
        setManualPathModalOpen(true);
      }
    } catch {
      setManualPathModalOpen(true);
    }
  };

  const handleManualPathSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = manualPathInput.trim();
    if (!trimmed) return;
    setManualPathModalOpen(false);
    setPendingPolicyDir(trimmed);
  };

  return (
    <section
      aria-label="Cerbos policy engine"
      className="rounded-xl border border-slate-200 bg-white p-4 shadow-2xs"
    >
      <div className="flex flex-col gap-3 lg:flex-row lg:items-start lg:justify-between">
        <div className="space-y-2">
          <div className="flex flex-wrap items-center gap-2">
            <div className="flex items-center gap-2">
              <Shield className="h-4 w-4 text-amber-700" />
              <h3 className="text-sm font-semibold text-slate-900">
                Cerbos Policy Engine
              </h3>
            </div>

            {/* Installed badge */}
            <span
              className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ring-1 ${
                status.installed
                  ? "bg-emerald-50 text-emerald-700 ring-emerald-200"
                  : "bg-slate-100 text-slate-600 ring-slate-200"
              }`}
            >
              {status.installed ? "Installed" : "Not installed"}
            </span>

            {/* Runtime status badge */}
            <span
              className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ring-1 ${runtimeBadgeClass}`}
            >
              {runtimeLabel}
            </span>

            {/* Registration badge */}
            <span
              className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ring-1 ${registrationBadgeClass}`}
            >
              {registrationLabel}
            </span>

            {/* Login start badge */}
            <span
              className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ring-1 ${
                status.loginEnabled
                  ? "bg-indigo-50 text-indigo-700 ring-indigo-200"
                  : "bg-slate-100 text-slate-600 ring-slate-200"
              }`}
            >
              {status.loginEnabled
                ? "Login start enabled"
                : "Login start disabled"}
            </span>
          </div>

          <p className="selectable text-xs text-slate-600">{status.detail}</p>

          <div className="flex items-start gap-2 rounded-lg border border-amber-200/80 bg-amber-50/70 px-3 py-2 text-xs text-amber-950">
            <Globe className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-700" />
            <span>
              <strong>Network exposure notice:</strong> Cerbos listens on HTTP{" "}
              <code className="font-mono">:3592</code> and gRPC{" "}
              <code className="font-mono">:3593</code> across all network
              interfaces (<code className="font-mono">0.0.0.0</code>) by
              default. Ensure local firewall rules match your environment.
            </span>
          </div>
        </div>

        {/* Action buttons */}
        <div className="flex flex-wrap items-center gap-2 shrink-0">
          {!status.installed && (
            <button
              type="button"
              onClick={() => setConfirmInstallOpen(true)}
              disabled={busy || !managerDetected}
              className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-medium text-white shadow-2xs hover:bg-amber-700 disabled:opacity-50"
            >
              <ShieldCheck className="h-3.5 w-3.5" />
              Review &amp; Install Cerbos
            </button>
          )}

          <button
            type="button"
            onClick={handlePickPolicyDirectory}
            disabled={busy || !status.installed}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
          >
            <Play className="h-3.5 w-3.5 text-emerald-600" />
            Start at Login…
          </button>

          <button
            type="button"
            onClick={() => setConfirmStopOpen(true)}
            disabled={
              busy ||
              (!status.installed &&
                status.running !== true &&
                status.registered !== true &&
                !status.loginEnabled)
            }
            className="inline-flex items-center gap-1.5 rounded-lg border border-red-200 bg-red-50 px-3 py-1.5 text-xs font-medium text-red-700 hover:bg-red-100 disabled:opacity-50"
          >
            <Square className="h-3.5 w-3.5" />
            Stop
          </button>
        </div>
      </div>

      {/* Manual Policy Directory Fallback Modal */}
      {manualPathModalOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/50 backdrop-blur-xs p-4"
          onClick={() => setManualPathModalOpen(false)}
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="cerbos-policy-modal-title"
            className="w-full max-w-md rounded-xl border border-slate-200 bg-white shadow-xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-slate-100 px-5 py-4">
              <div className="flex items-center gap-2.5">
                <FolderOpen className="h-4 w-4 text-amber-700" />
                <h4
                  id="cerbos-policy-modal-title"
                  className="text-sm font-semibold text-slate-900"
                >
                  Select Cerbos Policy Directory
                </h4>
              </div>
              <button
                type="button"
                onClick={() => setManualPathModalOpen(false)}
                aria-label="Close policy path dialog"
                className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-600"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <form onSubmit={handleManualPathSubmit} className="p-5 space-y-4">
              <div>
                <label
                  htmlFor="cerbos-policy-path-input"
                  className="block text-xs font-medium text-slate-700 mb-1.5"
                >
                  Existing policy directory path
                </label>
                <input
                  id="cerbos-policy-path-input"
                  type="text"
                  value={manualPathInput}
                  onChange={(e) => setManualPathInput(e.target.value)}
                  placeholder="/path/to/cerbos/policies"
                  autoFocus
                  className="w-full rounded-lg border border-slate-300 px-3 py-2 font-mono text-xs text-slate-900 focus:border-amber-500 focus:outline-none focus:ring-2 focus:ring-amber-500/20"
                />
              </div>

              <div className="flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setManualPathModalOpen(false)}
                  className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  disabled={!manualPathInput.trim()}
                  className="rounded-lg bg-amber-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-amber-700 disabled:opacity-50"
                >
                  Continue
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* Confirm Install Cerbos */}
      <ConfirmDialog
        open={confirmInstallOpen}
        title="Trust Third-Party Source & Install Cerbos?"
        description={thirdPartyTrustDescription}
        details={
          os === "windows" ? "scoop bucket / cerbos" : "cerbos/tap/cerbos"
        }
        confirmLabel="Trust & Install Cerbos"
        variant="warning"
        busy={busy}
        onCancel={() => setConfirmInstallOpen(false)}
        onConfirm={() => {
          setConfirmInstallOpen(false);
          onInstallCerbos();
        }}
      />

      {/* Confirm Start Cerbos at Login with Policy Directory */}
      <ConfirmDialog
        open={pendingPolicyDir !== null}
        title="Start Cerbos at Login?"
        description="This registers a user-level login service for Cerbos serving policies from the selected directory. Cerbos listens on HTTP :3592 and gRPC :3593 across all network interfaces by default."
        details={pendingPolicyDir}
        confirmLabel="Start Cerbos at Login"
        variant="warning"
        busy={busy}
        onCancel={() => setPendingPolicyDir(null)}
        onConfirm={() => {
          const dir = pendingPolicyDir;
          setPendingPolicyDir(null);
          if (dir) {
            onStartCerbos(dir);
          }
        }}
      />

      {/* Confirm Stop Cerbos */}
      <ConfirmDialog
        open={confirmStopOpen}
        title="Stop & Unregister Cerbos?"
        description="This stops the managed Cerbos user service and disables its automatic login registration. Unmanaged Cerbos processes started manually outside this app are not affected."
        confirmLabel="Stop Cerbos"
        variant="destructive"
        busy={busy}
        onCancel={() => setConfirmStopOpen(false)}
        onConfirm={() => {
          setConfirmStopOpen(false);
          onStopCerbos();
        }}
      />
    </section>
  );
};
