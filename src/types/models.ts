export type OsPlatform = "macos" | "linux" | "windows";

export type ServiceAction =
  | "run"
  | "start"
  | "stop"
  | "restart"
  | "enableAtLogin"
  | "disableAtLogin"
  | "uninstall";

export interface ManagedService {
  id: string;
  name: string;
  status: string;
  running: boolean | null;
  registered: boolean | null;
  pid: number | null;
  user: string | null;
  logPath: string | null;
  errorLogPath: string | null;
}

export interface CatalogItem {
  id: string;
  name: string;
  description: string;
  formula: string;
  note: string | null;
}

export interface CerbosStatus {
  installed: boolean;
  registered: boolean | null;
  running: boolean | null;
  loginEnabled: boolean;
  detail: string;
}

export interface TemporalStatus {
  installed: boolean;
  running: boolean;
  webUiAddress: string;
}

export interface ServiceDetail {
  title: string;
  lines: string[];
}

export interface LogEntry {
  label: string;
  path: string;
  text: string;
  truncated: boolean;
}

export interface ServiceLogs {
  title: string;
  entries: LogEntry[];
}

export interface AppSnapshot {
  os: OsPlatform;
  packageManagerName: string;
  managerPath: string | null;
  prefix: string | null;
  services: ManagedService[];
  catalog: CatalogItem[];
  cerbosStatus: CerbosStatus | null;
  temporalStatus: TemporalStatus;
  message: string;
  error: string | null;
}

export interface ActionResponse {
  snapshot: AppSnapshot;
  output: string;
  error: string | null;
}

export interface SearchResponse {
  results: CatalogItem[];
  output: string;
  error: string | null;
}

export interface InstallManagerResponse {
  output: string;
  error: string | null;
}
