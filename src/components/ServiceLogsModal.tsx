import React, { useEffect } from "react";
import { AlertTriangle, FileText, RefreshCw, X } from "lucide-react";
import type { ServiceLogs } from "../types/models";

export interface ServiceLogsModalProps {
  open: boolean;
  loading: boolean;
  logs: ServiceLogs | null;
  error: string | null;
  onRefresh: () => void;
  onClose: () => void;
}

export const ServiceLogsModal: React.FC<ServiceLogsModalProps> = ({
  open,
  loading,
  logs,
  error,
  onRefresh,
  onClose,
}) => {
  useEffect(() => {
    if (!open) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/50 backdrop-blur-xs p-4"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="service-logs-modal-title"
        className="flex max-h-[88vh] w-full max-w-3xl flex-col rounded-xl border border-slate-200 bg-white shadow-xl"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="flex items-center justify-between border-b border-slate-100 px-5 py-4">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-amber-100/80 text-amber-800">
              <FileText className="h-4 w-4" />
            </div>
            <h2
              id="service-logs-modal-title"
              className="text-base font-semibold text-slate-900"
            >
              {logs?.title ?? "Service Logs"}
            </h2>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onRefresh}
              disabled={loading}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`}
              />
              Refresh
            </button>
            <button
              type="button"
              onClick={onClose}
              aria-label="Close service logs"
              className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-600"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-5 space-y-4">
          <div className="flex items-start gap-2 rounded-lg border border-amber-200/80 bg-amber-50/70 px-3 py-2 text-xs text-amber-950">
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-700" />
            <span>
              Avoid sharing raw log files publicly — service logs may contain
              tokens, connection strings, or local file paths.
            </span>
          </div>

          {loading && !logs ? (
            <div className="py-10 text-center text-xs text-slate-500">
              Reading service log files…
            </div>
          ) : error ? (
            <div className="rounded-lg border border-red-200 bg-red-50 p-3 text-xs text-red-800">
              {error}
            </div>
          ) : logs && logs.entries.length > 0 ? (
            <div className="space-y-4">
              {logs.entries.map((entry, idx) => (
                <div
                  key={`${entry.label}-${entry.path}-${idx}`}
                  className="overflow-hidden rounded-xl border border-slate-200 bg-slate-950"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-800 bg-slate-900 px-3.5 py-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="rounded bg-amber-500/20 px-2 py-0.5 text-[11px] font-semibold text-amber-300 ring-1 ring-amber-500/30">
                        {entry.label}
                      </span>
                      {entry.path && (
                        <code className="selectable break-all font-mono text-[11px] text-slate-400">
                          {entry.path}
                        </code>
                      )}
                    </div>

                    {entry.truncated && (
                      <span className="text-[11px] font-medium text-amber-400">
                        Showing the last 128 KiB.
                      </span>
                    )}
                  </div>

                  <div className="max-h-72 overflow-auto p-3.5">
                    {entry.text ? (
                      <pre className="selectable whitespace-pre-wrap break-words font-mono text-xs leading-relaxed text-slate-200">
                        {entry.text}
                      </pre>
                    ) : (
                      <p className="text-xs italic text-slate-500">
                        (Log file is empty)
                      </p>
                    )}
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <div className="rounded-xl border border-dashed border-slate-300 bg-slate-50 px-4 py-8 text-center text-xs text-slate-500">
              No log files were reported or found on disk for this service.
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="flex items-center justify-end border-t border-slate-100 bg-slate-50/70 px-5 py-3 rounded-b-xl">
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg border border-slate-300 bg-white px-4 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
          >
            Close
          </button>
        </div>
      </div>
    </div>
  );
};
