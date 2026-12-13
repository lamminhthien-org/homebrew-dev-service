import React from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Clock, Download, ExternalLink, Lock, Play, Square } from "lucide-react";
import type { TemporalStatus } from "../types/models";

export interface TemporalPanelProps {
  managerDetected: boolean;
  temporalStatus: TemporalStatus;
  busy: boolean;
  onInstallTemporal: () => Promise<void> | void;
  onStartTemporal: () => Promise<void> | void;
  onStopTemporal: () => Promise<void> | void;
  onError?: (message: string) => void;
}

export const TemporalPanel: React.FC<TemporalPanelProps> = ({
  managerDetected,
  temporalStatus,
  busy,
  onInstallTemporal,
  onStartTemporal,
  onStopTemporal,
  onError,
}) => {
  const handleOpenWebUi = async () => {
    try {
      await openUrl(temporalStatus.webUiAddress);
    } catch (err) {
      if (onError) {
        onError(
          err instanceof Error
            ? err.message
            : "Unable to open Temporal Web UI URL.",
        );
      }
    }
  };

  return (
    <section
      aria-label="Temporal local dev server"
      className="rounded-xl border border-slate-200 bg-white p-4 shadow-2xs"
    >
      <div className="flex flex-col gap-3 lg:flex-row lg:items-start lg:justify-between">
        <div className="space-y-2">
          <div className="flex flex-wrap items-center gap-2">
            <div className="flex items-center gap-2">
              <Clock className="h-4 w-4 text-amber-700" />
              <h3 className="text-sm font-semibold text-slate-900">
                Temporal Local Dev Server
              </h3>
            </div>

            <span
              className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ring-1 ${
                temporalStatus.installed
                  ? "bg-emerald-50 text-emerald-700 ring-emerald-200"
                  : "bg-slate-100 text-slate-600 ring-slate-200"
              }`}
            >
              {temporalStatus.installed ? "Installed" : "Not installed"}
            </span>

            <span
              className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ring-1 ${
                temporalStatus.running
                  ? "bg-emerald-50 text-emerald-700 ring-emerald-200"
                  : "bg-slate-100 text-slate-600 ring-slate-200"
              }`}
            >
              {temporalStatus.running ? "Running" : "Stopped"}
            </span>
          </div>

          <div className="flex items-start gap-2 rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-700">
            <Lock className="mt-0.5 h-3.5 w-3.5 shrink-0 text-slate-500" />
            <span>
              <strong>Loopback &amp; session-scoped:</strong> Binds strictly to
              local loopback (<code className="font-mono">127.0.0.1:7233</code>{" "}
              gRPC server, <code className="font-mono">127.0.0.1:8233</code>{" "}
              Web UI) for local development and stops automatically when this
              app exits.
            </span>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 shrink-0">
          {!temporalStatus.installed && (
            <button
              type="button"
              onClick={onInstallTemporal}
              disabled={busy || !managerDetected}
              className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-medium text-white shadow-2xs hover:bg-amber-700 disabled:opacity-50"
            >
              <Download className="h-3.5 w-3.5" />
              Install Temporal CLI
            </button>
          )}

          <button
            type="button"
            onClick={onStartTemporal}
            disabled={
              busy || !temporalStatus.installed || temporalStatus.running
            }
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
          >
            <Play className="h-3.5 w-3.5 text-emerald-600" />
            Start Dev Server
          </button>

          <button
            type="button"
            onClick={onStopTemporal}
            disabled={busy || !temporalStatus.running}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
          >
            <Square className="h-3.5 w-3.5 text-slate-600" />
            Stop
          </button>

          <button
            type="button"
            onClick={handleOpenWebUi}
            disabled={!temporalStatus.running}
            className="inline-flex items-center gap-1.5 rounded-lg border border-amber-300 bg-amber-50 px-3 py-1.5 text-xs font-medium text-amber-900 hover:bg-amber-100 disabled:opacity-50"
          >
            <ExternalLink className="h-3.5 w-3.5" />
            Open Web UI
          </button>
        </div>
      </div>
    </section>
  );
};
