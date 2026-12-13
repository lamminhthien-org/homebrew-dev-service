import React from "react";
import { CheckCircle2, Clock, Terminal, Trash2, XCircle } from "lucide-react";

export interface ActivityPageProps {
  output: string;
  lastUpdatedAt: string | null;
  lastStatus: "idle" | "running" | "success" | "error";
  lastActionLabel: string | null;
  onClear: () => void;
}

export const ActivityPage: React.FC<ActivityPageProps> = ({
  output,
  lastUpdatedAt,
  lastStatus,
  lastActionLabel,
  onClear,
}) => {
  const statusBadge = () => {
    switch (lastStatus) {
      case "running":
        return (
          <span className="inline-flex items-center gap-1.5 rounded-full bg-amber-500/20 px-2.5 py-0.5 text-[11px] font-medium text-amber-300 ring-1 ring-amber-500/40">
            <span className="h-2 w-2 animate-pulse rounded-full bg-amber-400" />
            Running
          </span>
        );
      case "success":
        return (
          <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/20 px-2.5 py-0.5 text-[11px] font-medium text-emerald-300 ring-1 ring-emerald-500/40">
            <CheckCircle2 className="h-3 w-3" />
            Completed
          </span>
        );
      case "error":
        return (
          <span className="inline-flex items-center gap-1 rounded-full bg-red-500/20 px-2.5 py-0.5 text-[11px] font-medium text-red-300 ring-1 ring-red-500/40">
            <XCircle className="h-3 w-3" />
            Error
          </span>
        );
      default:
        return (
          <span className="inline-flex items-center gap-1 rounded-full bg-slate-700 px-2.5 py-0.5 text-[11px] font-medium text-slate-300">
            Idle
          </span>
        );
    }
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-bold tracking-tight text-slate-900">
            Activity
          </h2>
          <p className="text-xs text-slate-500">
            Command execution output and diagnostic logs from the latest
            operation.
          </p>
        </div>

        {output && (
          <button
            type="button"
            onClick={onClear}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
          >
            <Trash2 className="h-3.5 w-3.5" />
            Clear Output
          </button>
        )}
      </div>

      {/* Terminal Output Card */}
      <div className="overflow-hidden rounded-xl border border-slate-800 bg-slate-950 shadow-sm">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-800 bg-slate-900/90 px-4 py-2.5">
          <div className="flex items-center gap-2.5">
            <Terminal className="h-4 w-4 text-amber-400" />
            <span className="text-xs font-medium text-slate-200">
              {lastActionLabel || "Latest Operation Output"}
            </span>
            {statusBadge()}
          </div>

          {lastUpdatedAt && (
            <div className="flex items-center gap-1.5 text-[11px] text-slate-400">
              <Clock className="h-3 w-3" />
              <span>{lastUpdatedAt}</span>
            </div>
          )}
        </div>

        <div className="max-h-[540px] min-h-[280px] overflow-auto p-4">
          {output ? (
            <pre className="selectable whitespace-pre-wrap break-words font-mono text-xs leading-relaxed text-slate-200">
              {output}
            </pre>
          ) : (
            <div className="flex h-52 flex-col items-center justify-center text-center text-xs text-slate-500">
              <Terminal className="mb-2 h-6 w-6 text-slate-600" />
              <p>No command output recorded in this session yet.</p>
              <p className="mt-0.5 text-[11px] text-slate-600">
                Start, stop, search, or install a service to inspect its CLI
                output here.
              </p>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
