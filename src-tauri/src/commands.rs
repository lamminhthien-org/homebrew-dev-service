use std::sync::{Arc, Mutex};
use tauri::State;

use crate::core::backend::PlatformBackend;
use crate::core::catalog::catalog_for_os;
use crate::core::inspector::inspect_service as inspect_service_core;
use crate::core::log_reader::read_logs;
use crate::core::temporal::{TemporalController, WEB_UI_ADDRESS};
use crate::core::validation::{is_cerbos_name, safe_name, safe_query};
use crate::models::{
    ActionResponse, AppSnapshot, CatalogItem, InstallManagerResponse, ManagedService,
    SearchResponse, ServiceAction, ServiceDetail, ServiceLogs,
};

#[derive(Default)]
struct CachedContext {
    manager_path: Option<String>,
    prefix: Option<String>,
    services: Vec<ManagedService>,
    search_results: Vec<CatalogItem>,
}

pub struct AppState {
    pub backend: Box<dyn PlatformBackend>,
    pub temporal: Arc<TemporalController>,
    cache: Mutex<CachedContext>,
}

impl AppState {
    pub fn new(backend: Box<dyn PlatformBackend>) -> Self {
        Self {
            backend,
            temporal: Arc::new(TemporalController::new()),
            cache: Mutex::new(CachedContext::default()),
        }
    }

    pub fn build_snapshot(&self) -> AppSnapshot {
        let os = self.backend.os();
        let refresh = self.backend.refresh();
        let temporal_status = self.temporal.status(refresh.prefix.as_deref());
        let catalog = catalog_for_os(os);

        if let Ok(mut guard) = self.cache.lock() {
            guard.manager_path = refresh.manager_path.clone();
            guard.prefix = refresh.prefix.clone();
            guard.services = refresh.services.clone();
        }

        AppSnapshot {
            os,
            package_manager_name: os.package_manager_name().to_string(),
            manager_path: refresh.manager_path,
            prefix: refresh.prefix,
            services: refresh.services,
            catalog,
            cerbos_status: refresh.cerbos_status,
            temporal_status,
            message: refresh.message,
            error: refresh.error,
        }
    }

    fn current_manager_path(&self) -> Result<String, String> {
        if let Ok(guard) = self.cache.lock() {
            if let Some(ref path) = guard.manager_path {
                return Ok(path.clone());
            }
        }
        let pm = self.backend.os().package_manager_name();
        Err(format!("{pm} was not found. Refresh and try again."))
    }

    fn current_prefix(&self) -> Result<String, String> {
        if let Ok(guard) = self.cache.lock() {
            if let Some(ref prefix) = guard.prefix {
                return Ok(prefix.clone());
            }
        }
        let refresh = self.backend.refresh();
        if let Some(prefix) = refresh.prefix {
            return Ok(prefix);
        }
        let pm = self.backend.os().package_manager_name();
        Err(format!("Could not determine the {pm} prefix."))
    }

    fn find_cached_service(&self, service_name: &str) -> Option<ManagedService> {
        self.cache.lock().ok().and_then(|guard| {
            guard
                .services
                .iter()
                .find(|s| s.name == service_name || s.id == service_name)
                .cloned()
        })
    }

    fn is_known_catalog_or_search_formula(&self, formula: &str) -> bool {
        let os = self.backend.os();
        if catalog_for_os(os).iter().any(|item| item.formula == formula) {
            return true;
        }
        self.cache
            .lock()
            .map(|guard| guard.search_results.iter().any(|item| item.formula == formula))
            .unwrap_or(false)
    }

    pub fn handle_perform_service_action(
        &self,
        service_name: &str,
        action: ServiceAction,
    ) -> ActionResponse {
        if !safe_name(service_name) {
            let msg = "Service name is invalid. Refresh and try again.".to_string();
            return ActionResponse {
                snapshot: self.build_snapshot(),
                output: msg.clone(),
                error: Some(msg),
            };
        }
        let Some(service) = self.find_cached_service(service_name) else {
            let msg = "Service is no longer in the current list. Refresh and try again.".to_string();
            return ActionResponse {
                snapshot: self.build_snapshot(),
                output: msg.clone(),
                error: Some(msg),
            };
        };
        let manager_path = match self.current_manager_path() {
            Ok(p) => p,
            Err(err) => {
                return ActionResponse {
                    snapshot: self.build_snapshot(),
                    output: err.clone(),
                    error: Some(err),
                };
            }
        };

        let result = self
            .backend
            .perform_service_action(&manager_path, &service, action);
        let snapshot = self.build_snapshot();
        match result {
            Ok(msg) => ActionResponse {
                output: format!("{msg} {}", snapshot.message),
                snapshot,
                error: None,
            },
            Err(err) => ActionResponse {
                output: err.clone(),
                snapshot,
                error: Some(err),
            },
        }
    }

    pub fn handle_install_package(&self, formula: &str) -> ActionResponse {
        if !safe_name(formula) || !self.is_known_catalog_or_search_formula(formula) {
            let msg = "Select a current catalog or search result.".to_string();
            return ActionResponse {
                snapshot: self.build_snapshot(),
                output: msg.clone(),
                error: Some(msg),
            };
        }
        if is_cerbos_name(formula) {
            let msg =
                "Cerbos requires explicit confirmation of its official third-party package source."
                    .to_string();
            return ActionResponse {
                snapshot: self.build_snapshot(),
                output: msg.clone(),
                error: Some(msg),
            };
        }
        let manager_path = match self.current_manager_path() {
            Ok(p) => p,
            Err(err) => {
                return ActionResponse {
                    snapshot: self.build_snapshot(),
                    output: err.clone(),
                    error: Some(err),
                };
            }
        };

        let result = self.backend.install_package(&manager_path, formula);
        let snapshot = self.build_snapshot();
        match result {
            Ok(msg) => ActionResponse {
                output: format!("{msg} {}", snapshot.message),
                snapshot,
                error: None,
            },
            Err(err) => ActionResponse {
                output: err.clone(),
                snapshot,
                error: Some(err),
            },
        }
    }

    pub fn handle_search_packages(&self, query: &str) -> SearchResponse {
        let trimmed = query.trim();
        let pm = self.backend.os().package_manager_name();
        if trimmed.len() < 2 {
            return SearchResponse {
                results: Vec::new(),
                output: format!("Enter at least two characters to search {pm} packages."),
                error: None,
            };
        }
        if !safe_query(trimmed) {
            let err =
                "Use letters, numbers, and package name characters (@, ., _, +, -) only."
                    .to_string();
            return SearchResponse {
                results: Vec::new(),
                output: err.clone(),
                error: Some(err),
            };
        }
        let manager_path = match self.current_manager_path() {
            Ok(p) => p,
            Err(err) => {
                return SearchResponse {
                    results: Vec::new(),
                    output: err.clone(),
                    error: Some(err),
                };
            }
        };

        match self.backend.search_packages(&manager_path, trimmed) {
            Ok(results) => {
                if let Ok(mut guard) = self.cache.lock() {
                    guard.search_results = results.clone();
                }
                let count = results.len();
                SearchResponse {
                    results,
                    output: format!(
                        "Found {count} packages via {pm}. A package may not provide a background service."
                    ),
                    error: None,
                }
            }
            Err(err) => SearchResponse {
                results: Vec::new(),
                output: err.clone(),
                error: Some(err),
            },
        }
    }

    pub fn handle_install_cerbos(&self, confirmed: bool) -> ActionResponse {
        if !confirmed {
            let err = "Cerbos installation cancelled: explicit trust confirmation is required."
                .to_string();
            return ActionResponse {
                snapshot: self.build_snapshot(),
                output: err.clone(),
                error: Some(err),
            };
        }
        let manager_path = match self.current_manager_path() {
            Ok(p) => p,
            Err(err) => {
                return ActionResponse {
                    snapshot: self.build_snapshot(),
                    output: err.clone(),
                    error: Some(err),
                };
            }
        };
        let result = self.backend.install_cerbos(&manager_path, true);
        let snapshot = self.build_snapshot();
        match result {
            Ok(msg) => ActionResponse {
                output: format!("{msg} {}", snapshot.message),
                snapshot,
                error: None,
            },
            Err(err) => ActionResponse {
                output: err.clone(),
                snapshot,
                error: Some(err),
            },
        }
    }

    pub fn handle_start_cerbos(&self, policy_directory: &str, confirmed: bool) -> ActionResponse {
        if !confirmed {
            let err =
                "Cerbos was not started: explicit confirmation of network exposure is required."
                    .to_string();
            return ActionResponse {
                snapshot: self.build_snapshot(),
                output: err.clone(),
                error: Some(err),
            };
        }
        let prefix = match self.current_prefix() {
            Ok(p) => p,
            Err(err) => {
                return ActionResponse {
                    snapshot: self.build_snapshot(),
                    output: err.clone(),
                    error: Some(err),
                };
            }
        };
        let result = self.backend.start_cerbos(&prefix, policy_directory, true);
        let snapshot = self.build_snapshot();
        match result {
            Ok(msg) => ActionResponse {
                output: format!("{msg} {}", snapshot.message),
                snapshot,
                error: None,
            },
            Err(err) => ActionResponse {
                output: err.clone(),
                snapshot,
                error: Some(err),
            },
        }
    }

    pub fn handle_stop_cerbos(&self) -> ActionResponse {
        let result = self.backend.stop_cerbos();
        let snapshot = self.build_snapshot();
        match result {
            Ok(msg) => ActionResponse {
                output: format!("{msg} {}", snapshot.message),
                snapshot,
                error: None,
            },
            Err(err) => ActionResponse {
                output: err.clone(),
                snapshot,
                error: Some(err),
            },
        }
    }

    pub fn handle_start_temporal(&self) -> ActionResponse {
        let prefix = match self.current_prefix() {
            Ok(p) => p,
            Err(err) => {
                return ActionResponse {
                    snapshot: self.build_snapshot(),
                    output: err.clone(),
                    error: Some(err),
                };
            }
        };
        let result = self.temporal.start(&prefix);
        let snapshot = self.build_snapshot();
        match result {
            Ok(()) => ActionResponse {
                output: format!(
                    "Temporal dev server started on 127.0.0.1:7233. Its Web UI is available at {WEB_UI_ADDRESS}; readiness is not verified."
                ),
                snapshot,
                error: None,
            },
            Err(err) => ActionResponse {
                output: err.clone(),
                snapshot,
                error: Some(err),
            },
        }
    }

    pub fn handle_stop_temporal(&self) -> ActionResponse {
        let stopped = self.temporal.stop();
        let snapshot = self.build_snapshot();
        if stopped {
            ActionResponse {
                output: "Temporal dev server stopped.".to_string(),
                snapshot,
                error: None,
            }
        } else {
            let err = "The app-managed Temporal dev server is not running.".to_string();
            ActionResponse {
                output: err.clone(),
                snapshot,
                error: Some(err),
            }
        }
    }
}

#[tauri::command]
pub async fn refresh_snapshot(state: State<'_, Arc<AppState>>) -> Result<AppSnapshot, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.build_snapshot())
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn install_package_manager(
    state: State<'_, Arc<AppState>>,
) -> Result<InstallManagerResponse, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || match state.backend.install_package_manager() {
        Ok(output) => InstallManagerResponse {
            output,
            error: None,
        },
        Err(err) => InstallManagerResponse {
            output: err.clone(),
            error: Some(err),
        },
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn perform_service_action(
    state: State<'_, Arc<AppState>>,
    service_name: String,
    action: ServiceAction,
) -> Result<ActionResponse, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.handle_perform_service_action(&service_name, action)
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn install_package(
    state: State<'_, Arc<AppState>>,
    formula: String,
) -> Result<ActionResponse, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.handle_install_package(&formula))
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn search_packages(
    state: State<'_, Arc<AppState>>,
    query: String,
) -> Result<SearchResponse, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.handle_search_packages(&query))
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn install_cerbos(
    state: State<'_, Arc<AppState>>,
    confirmed: bool,
) -> Result<ActionResponse, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.handle_install_cerbos(confirmed))
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn start_cerbos(
    state: State<'_, Arc<AppState>>,
    policy_directory: String,
    confirmed: bool,
) -> Result<ActionResponse, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.handle_start_cerbos(&policy_directory, confirmed)
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn stop_cerbos(state: State<'_, Arc<AppState>>) -> Result<ActionResponse, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.handle_stop_cerbos())
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn start_temporal(state: State<'_, Arc<AppState>>) -> Result<ActionResponse, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.handle_start_temporal())
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn stop_temporal(state: State<'_, Arc<AppState>>) -> Result<ActionResponse, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.handle_stop_temporal())
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn inspect_service(
    state: State<'_, Arc<AppState>>,
    service_name: String,
    pid: Option<u32>,
) -> Result<ServiceDetail, String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let prefix = state.current_prefix().ok();
        let os = state.backend.os();
        let lines = inspect_service_core(&service_name, prefix.as_deref(), os, pid);
        ServiceDetail {
            title: service_name,
            lines,
        }
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn read_service_logs(
    service_name: String,
    log_path: Option<String>,
    error_log_path: Option<String>,
) -> Result<ServiceLogs, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let entries = read_logs(log_path.as_deref(), error_log_path.as_deref());
        ServiceLogs {
            title: service_name,
            entries,
        }
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))
}
