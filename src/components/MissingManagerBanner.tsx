import React from "react";
import { Download, RefreshCw, Terminal } from "lucide-react";
import type { OsPlatform } from "../types/models";

export interface MissingManagerBannerProps {
  os: OsPlatform;
  packageManagerName: string;
  busy: boolean;
  onRefresh: () => void;
  onInstall: () => void;
}

export const MissingManagerBanner: React.FC<MissingManagerBannerProps> = ({
  os,
  packageManagerName,
  busy,
  onRefresh,
  onInstall,
}) => {
  const title =
    os === "windows" ? "Scoop wasn't detected" : "Homebrew wasn't detected";

  const guidance =
    os === "macos"
      ? "The official interactive installer opens in Terminal.app, and macOS may prompt for Automation permission. Complete the prompts in Terminal, then click Refresh."
      : os === "linux"
        ? "The interactive installer opens in a desktop terminal emulator (or falls back to the brew.sh CLI instructions). Complete the installation prompts, then click Refresh."
        : "The interactive user-space installer opens in PowerShell without requiring Administrator privileges. Complete the setup prompts, then click Refresh.";

  return (
    <div className="rounded-xl border border-amber-300/80 bg-amber-50/90 p-4 shadow-2xs">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <div className="flex items-start gap-3">
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-amber-200/70 text-amber-900">
            <Terminal className="h-5 w-5" />
          </div>
          <div>
            <h2 className="text-sm font-semibold text-amber-950">{title}</h2>
            <p className="mt-1 text-xs leading-relaxed text-amber-900/90">
              {guidance}
            </p>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2 self-end sm:self-center">
          <button
            type="button"
            onClick={onRefresh}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-3 py-1.5 text-xs font-medium text-amber-950 hover:bg-amber-100/60 disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${busy ? "animate-spin" : ""}`} />
            Refresh
          </button>
          <button
            type="button"
            onClick={onInstall}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-lg bg-amber-700 px-3.5 py-1.5 text-xs font-medium text-white shadow-2xs hover:bg-amber-800 disabled:opacity-50"
          >
            <Download className="h-3.5 w-3.5" />
            Install {packageManagerName}
          </button>
        </div>
      </div>
    </div>
  );
};
