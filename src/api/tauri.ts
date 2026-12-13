import { invoke } from "@tauri-apps/api/core";
import type {
  ActionResponse,
  AppSnapshot,
  InstallManagerResponse,
  SearchResponse,
  ServiceAction,
  ServiceDetail,
  ServiceLogs,
} from "../types/models";

export const api = {
  refresh: () => invoke<AppSnapshot>("refresh_snapshot"),

  installPackageManager: () =>
    invoke<InstallManagerResponse>("install_package_manager"),

  performServiceAction: (serviceName: string, action: ServiceAction) =>
    invoke<ActionResponse>("perform_service_action", { serviceName, action }),

  installPackage: (formula: string) =>
    invoke<ActionResponse>("install_package", { formula }),

  searchPackages: (query: string) =>
    invoke<SearchResponse>("search_packages", { query }),

  installCerbos: (confirmed: boolean) =>
    invoke<ActionResponse>("install_cerbos", { confirmed }),

  startCerbos: (policyDirectory: string, confirmed: boolean) =>
    invoke<ActionResponse>("start_cerbos", { policyDirectory, confirmed }),

  stopCerbos: () => invoke<ActionResponse>("stop_cerbos"),

  startTemporal: () => invoke<ActionResponse>("start_temporal"),

  stopTemporal: () => invoke<ActionResponse>("stop_temporal"),

  inspectService: (serviceName: string, pid: number | null) =>
    invoke<ServiceDetail>("inspect_service", { serviceName, pid }),

  readServiceLogs: (
    serviceName: string,
    logPath: string | null,
    errorLogPath: string | null,
  ) =>
    invoke<ServiceLogs>("read_service_logs", {
      serviceName,
      logPath,
      errorLogPath,
    }),
};
