import React, { useEffect } from "react";
import { Info, ShieldAlert, X } from "lucide-react";
import type { ServiceDetail } from "../types/models";

export interface ServiceDetailModalProps {
  open: boolean;
  loading: boolean;
  detail: ServiceDetail | null;
  error: string | null;
  onClose: () => void;
}

export const ServiceDetailModal: React.FC<ServiceDetailModalProps> = ({
  open,
  loading,
  detail,
  error,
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
        aria-labelledby="service-detail-modal-title"
        className="flex max-h-[85vh] w-full max-w-2xl flex-col rounded-xl border border-slate-200 bg-white shadow-xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between border-b border-slate-100 px-5 py-4">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-amber-100/80 text-amber-800">
              <Info className="h-4 w-4" />
            </div>
            <h2
              id="service-detail-modal-title"
              className="text-base font-semibold text-slate-900"
            >
              {detail?.title ?? "Service Details"}
            </h2>
          </div>

          <button
            type="button"
            onClick={onClose}
            aria-label="Close service details"
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-600"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-5 space-y-3">
          {loading ? (
            <div className="py-10 text-center text-xs text-slate-500">
              Inspecting configuration paths, ports, and credential guidance…
            </div>
          ) : error ? (
            <div className="rounded-lg border border-red-200 bg-red-50 p-3 text-xs text-red-800">
              {error}
            </div>
          ) : detail && detail.lines.length > 0 ? (
            <>
              <div className="flex items-start gap-2 rounded-lg border border-amber-200/80 bg-amber-50/70 px-3 py-2 text-xs text-amber-950">
                <ShieldAlert className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-700" />
                <span>
                  Candidate configuration paths, default ports, and CLI hints
                  are best-effort guidance. Secrets and passwords are never read
                  or displayed.
                </span>
              </div>

              <div className="space-y-2">
                {detail.lines.map((line, idx) => (
                  <div
                    key={idx}
                    className="rounded-lg border border-slate-200 bg-slate-50/80 px-3.5 py-2.5"
                  >
                    <pre className="selectable whitespace-pre-wrap break-words font-mono text-xs leading-relaxed text-slate-800">
                      {line}
                    </pre>
                  </div>
                ))}
              </div>
            </>
          ) : (
            <div className="py-8 text-center text-xs text-slate-500">
              No additional details reported for this service.
            </div>
          )}
        </div>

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
