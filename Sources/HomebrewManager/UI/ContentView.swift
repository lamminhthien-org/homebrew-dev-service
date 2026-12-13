import AppKit
import SwiftUI

struct ContentView: View {
    @ObservedObject private var model: BrewManager
    @State private var selection: ManagerSection = .services
    @State private var catalogSearch = ""
    @State private var showingServiceDetail = false
    @State private var logService: ManagedService?
    @State private var confirmation: Confirmation?
    @State private var searchedFormulaQuery: String?

    private enum Confirmation {
        case service(ManagedService, ServiceAction)
        case installCerbos
        case startCerbos(policyDirectory: String)
        case stopCerbos
    }

    init(model: BrewManager) {
        self.model = model
    }

    init() {
        self.init(model: BrewManager())
    }

    public var body: some View {
        NavigationSplitView {
            sidebar
        } detail: {
            ScrollView {
                VStack(spacing: 0) {
                    if let errorMessage = model.errorMessage, !errorMessage.isEmpty {
                        ErrorBanner(message: errorMessage) {
                            model.errorMessage = nil
                        }
                        .padding(.horizontal, 24)
                        .padding(.top, 18)
                    }

                    if model.brewPath == nil {
                        homebrewMissingBanner
                            .padding(.horizontal, 24)
                            .padding(.top, 18)
                    }

                    Group {
                        switch selection {
                        case .services:
                            servicesPage
                        case .catalog:
                            catalogPage
                        case .activity:
                            activityPage
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .topLeading)
                }
            }
            .background(Color(nsColor: .windowBackgroundColor))
        }
        .navigationSplitViewStyle(.balanced)
        .frame(minWidth: 850, minHeight: 600)
        .confirmationDialog(
            "Confirm action",
            isPresented: Binding(
                get: { confirmation != nil },
                set: { if !$0 { confirmation = nil } }
            ),
            titleVisibility: .visible
        ) {
            switch confirmation {
            case let .service(service, action):
                Button("\(action.title) \(service.name)", role: action == .uninstall ? .destructive : nil) {
                    model.perform(action, on: service)
                    confirmation = nil
                }
            case .installCerbos:
                Button("Trust and install cerbos/tap/cerbos") {
                    model.installCerbos(confirmed: true)
                    confirmation = nil
                }
            case let .startCerbos(policyDirectory):
                Button("Start Cerbos at Login") {
                    model.startCerbos(policyDirectory: policyDirectory, confirmed: true)
                    confirmation = nil
                }
            case .stopCerbos:
                Button("Stop Cerbos", role: .destructive) {
                    model.stopCerbos()
                    confirmation = nil
                }
            case nil:
                EmptyView()
            }
            Button("Cancel", role: .cancel) {
                confirmation = nil
            }
        } message: {
            switch confirmation {
            case let .service(service, .uninstall):
                Text("Uninstall the Homebrew formula \(service.name)? This removes the installed formula. Its data and configuration may remain on disk.")
            case let .service(service, .enableAtLogin):
                Text("Restart \(service.name) and register it with Homebrew to start at your user login? Review its configuration and network exposure before continuing.")
            case let .service(service, .disableAtLogin):
                Text(service.running == true
                    ? "Stop and rerun \(service.name) without login registration? If rerunning fails, it may remain stopped."
                    : "Unregister \(service.name) from login startup? It will remain stopped.")
            case .service:
                Text("Some services listen on all network interfaces. Cerbos defaults to HTTP :3592 and gRPC :3593 bound to all interfaces. Verify the service’s configuration and network exposure before continuing.")
            case .installCerbos:
                Text("This adds and persistently configures the third-party tap cerbos/tap, then installs cask cerbos/tap/cerbos from https://github.com/cerbos/homebrew-tap. Its cask and tap can run installation scripts, including an xattr postflight operation. If cask installation fails, the tap remains configured. Continue only if you trust this source and behavior.")
            case let .startCerbos(policyDirectory):
                Text("Cerbos defaults to HTTP :3592 and gRPC :3593 bound to all interfaces, which may expose the service to your network. Starting creates a persistent per-user launchd job to run at login. Confirm you have reviewed access controls and intend to use this existing policy directory: \(policyDirectory)")
            case .stopCerbos:
                Text("Stop the Cerbos service?")
            case nil:
                EmptyView()
            }
        }
        .sheet(isPresented: $showingServiceDetail) {
            ServiceDetailSheet(detail: model.detail)
        }
        .sheet(item: $logService) { service in
            ServiceLogsSheet(logs: model.logs, isBusy: model.isBusy) {
                model.loadLogs(service)
            }
        }
    }

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 11) {
                Image(systemName: "mug.fill")
                    .font(.system(size: 21, weight: .semibold))
                    .foregroundStyle(Color(red: 0.53, green: 0.31, blue: 0.18))
                    .frame(width: 42, height: 42)
                    .background(Color(red: 0.96, green: 0.91, blue: 0.84), in: RoundedRectangle(cornerRadius: 12))

                VStack(alignment: .leading, spacing: 2) {
                    Text("Homebrew")
                        .font(.headline)
                    Text("Dev Service Manager")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .padding(.horizontal, 8)
            .padding(.top, 16)

            List(selection: $selection) {
                Label("Services", systemImage: "gearshape.2")
                    .tag(ManagerSection.services)
                Label("Catalog", systemImage: "shippingbox")
                    .tag(ManagerSection.catalog)
                Label("Activity", systemImage: "text.alignleft")
                    .tag(ManagerSection.activity)
            }
            .listStyle(.sidebar)

            VStack(alignment: .leading, spacing: 7) {
                Label(
                    model.brewPath == nil ? "Homebrew not detected" : "Homebrew available",
                    systemImage: model.brewPath == nil ? "exclamationmark.circle" : "checkmark.circle.fill"
                )
                .font(.caption.weight(.medium))
                .foregroundStyle(model.brewPath == nil ? Color.secondary : Color.green)

                if let path = model.brewPath {
                    Text(path)
                        .font(.system(size: 10, design: .monospaced))
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                        .textSelection(.enabled)
                } else {
                    Button("Check again") {
                        model.refresh()
                    }
                    .font(.caption)
                    .buttonStyle(.link)
                    .disabled(model.isBusy)
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.primary.opacity(0.035), in: RoundedRectangle(cornerRadius: 10))
            .padding(.horizontal, 12)
            .padding(.bottom, 14)
        }
        .frame(minWidth: 190, idealWidth: 220)
    }

    private var homebrewMissingBanner: some View {
        Panel {
            HStack(alignment: .top, spacing: 14) {
                Image(systemName: "shippingbox")
                    .font(.title2)
                    .foregroundStyle(.orange)
                    .frame(width: 40, height: 40)
                    .background(.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 11))

                VStack(alignment: .leading, spacing: 6) {
                    Text("Homebrew wasn’t detected")
                        .font(.headline)
                    Text("Refresh to check again, or install Homebrew to manage services and packages.")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                    Text("The installer runs interactively in Terminal. macOS may ask permission for this app to control Terminal. Complete any prompts there, then return and refresh. If Terminal does not open or Automation is denied, install Homebrew manually and refresh; this app does not collect passwords or wait for installation to finish.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 2)

                    HStack {
                        Button {
                            model.refresh()
                        } label: {
                            Label("Refresh", systemImage: "arrow.clockwise")
                        }
                        .disabled(model.isBusy)

                        Button {
                            model.installHomebrew()
                        } label: {
                            Label("Install Homebrew", systemImage: "arrow.down.to.line")
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(model.isBusy)
                    }
                    .padding(.top, 5)
                }
                Spacer(minLength: 0)
            }
        }
    }

    private var servicesPage: some View {
        VStack(alignment: .leading, spacing: 18) {
            PageHeading(
                title: "Services",
                subtitle: "Check service status and control Homebrew-managed processes."
            ) {
                Button {
                    model.refresh()
                } label: {
                    Label("Refresh", systemImage: "arrow.clockwise")
                }
                .disabled(model.isBusy)
            }

            Panel {
                VStack(alignment: .leading, spacing: 9) {
                    Label("Current user scope", systemImage: "person.crop.circle")
                        .font(.subheadline.weight(.semibold))
                    Text("This view reflects services in the current user’s Homebrew context; it is not a system-wide service dashboard.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Text("Use the login-start control on each service to choose whether Homebrew starts it at your next login.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            CerbosStatusPanel(
                status: model.cerbosStatus,
                isBusy: model.isBusy,
                onInstall: { confirmation = .installCerbos },
                onStart: { confirmation = .startCerbos(policyDirectory: $0) },
                onStop: { confirmation = .stopCerbos }
            )

            TemporalStatusPanel(
                status: model.temporalStatus,
                isBusy: model.isBusy,
                onInstall: { model.installTemporal() },
                onStart: { model.startTemporal() },
                onStop: { model.stopTemporal() }
            )

            if model.isBusy {
                ProgressView("Working…")
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 4)
            }

            if model.services.isEmpty {
                EmptyState(
                    symbol: "gearshape.2",
                    title: model.brewPath == nil ? "Homebrew is needed to list services" : "No services to show",
                    message: model.brewPath == nil
                        ? "Install or locate Homebrew, then refresh this view."
                        : "Refresh to check again after installing a formula that provides a service."
                )
            } else {
                LazyVStack(spacing: 12) {
                    ForEach(model.services) { service in
                        ServiceCard(
                            service: service,
                            isBusy: model.isBusy,
                            onAction: { action in
                                if action == .stop {
                                    model.perform(action, on: service)
                                } else {
                                    confirmation = .service(service, action)
                                }
                            },
                            onInspect: {
                                model.detail = nil
                                model.inspect(service)
                                showingServiceDetail = true
                            },
                            onLogs: {
                                model.logs = nil
                                model.loadLogs(service)
                                logService = service
                            }
                        )
                    }
                }
                .padding(.bottom, 10)
            }
        }
        .padding(24)
    }

    private var catalogPage: some View {
        VStack(alignment: .leading, spacing: 18) {
            PageHeading(
                title: "Service Catalog",
                subtitle: "Browse suggestions or search Homebrew for any formula."
            ) {
                Button {
                    model.refresh()
                } label: {
                    Label("Refresh", systemImage: "arrow.clockwise")
                }
                .disabled(model.isBusy)
            }

            Panel {
                VStack(alignment: .leading, spacing: 12) {
                    Label("Search and install with care", systemImage: "info.circle")
                        .font(.subheadline.weight(.semibold))
                    Text("Search results include formulae that may not provide a service. Installing any package can download and run third-party software; review its source and documentation first.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Text("Search requires at least two characters. Results come from Homebrew and are not a safety review or a guarantee that a formula provides a service.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    HStack(spacing: 10) {
                        HStack(spacing: 8) {
                            Image(systemName: "magnifyingglass")
                                .foregroundStyle(.secondary)
                            TextField("Search suggestions or formulae", text: $catalogSearch)
                                .textFieldStyle(.plain)
                                .onSubmit(searchHomebrewFormulas)
                        }
                        .padding(10)
                        .background(Color.primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 8))

                        Button(action: searchHomebrewFormulas) {
                            Label("Search Homebrew", systemImage: "magnifyingglass")
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(
                            model.isBusy
                                || model.brewPath == nil
                                || catalogSearch.trimmingCharacters(in: .whitespacesAndNewlines).count < 2
                        )
                    }
                }
            }

            if model.isBusy {
                ProgressView("Working…")
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 4)
            }

            let matchingItems = model.catalog.filter { item in
                catalogSearch.isEmpty
                    || item.name.localizedCaseInsensitiveContains(catalogSearch)
                    || item.description.localizedCaseInsensitiveContains(catalogSearch)
                    || item.formula.localizedCaseInsensitiveContains(catalogSearch)
            }

            LazyVStack(alignment: .leading, spacing: 18) {
                if !model.formulaSearchResults.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Homebrew formula results\(searchedFormulaQuery.map { " for “\($0)”" } ?? "")")
                            .font(.headline)
                        Text("A formula is not necessarily a service. Check what it installs and whether it runs a background service before installing.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        ForEach(model.formulaSearchResults) { item in
                            CatalogCard(
                                item: item,
                                isBusy: model.isBusy || model.brewPath == nil,
                                showsServiceWarning: true,
                                isCerbos: item.isCerbos
                            ) {
                                installCatalogItem(item)
                            }
                        }
                    }
                } else if let searchedFormulaQuery, !model.isBusy {
                    EmptyState(
                        symbol: "magnifyingglass",
                        title: "No formula results found",
                        message: "Homebrew returned no formulae for “\(searchedFormulaQuery)”. Try a broader search."
                    )
                }

                VStack(alignment: .leading, spacing: 10) {
                    Text("Suggested packages")
                        .font(.headline)
                    if matchingItems.isEmpty {
                        EmptyState(
                            symbol: "shippingbox",
                            title: catalogSearch.isEmpty ? "No suggestions available" : "No matching suggestions",
                            message: catalogSearch.isEmpty
                                ? "Refresh to load the available service catalog."
                                : "Search Homebrew to find other formulae."
                        )
                    } else {
                        ForEach(matchingItems) { item in
                            CatalogCard(
                                item: item,
                                isBusy: model.isBusy || model.brewPath == nil,
                                showsServiceWarning: false,
                                isCerbos: item.isCerbos
                            ) {
                                installCatalogItem(item)
                            }
                        }
                    }
                }
            }
            .padding(.bottom, 10)
        }
        .padding(24)
    }

    private func searchHomebrewFormulas() {
        let query = catalogSearch.trimmingCharacters(in: .whitespacesAndNewlines)
        guard query.count >= 2, !model.isBusy, model.brewPath != nil else { return }
        searchedFormulaQuery = query
        model.formulaSearchResults = []
        model.searchFormulas(query)
    }

    private func installCatalogItem(_ item: CatalogItem) {
        if item.isCerbos {
            confirmation = .installCerbos
        } else {
            model.install(item)
        }
    }

    private var activityPage: some View {
        VStack(alignment: .leading, spacing: 18) {
            PageHeading(
                title: "Activity",
                subtitle: "Output from the latest Homebrew operation."
            ) {
                if model.isBusy {
                    ProgressView()
                        .controlSize(.small)
                    Text("Working…")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
            }

            Panel {
                VStack(alignment: .leading, spacing: 12) {
                    HStack {
                        Label("Command output", systemImage: "terminal")
                            .font(.subheadline.weight(.semibold))
                        Spacer()
                        if model.output.isEmpty {
                            Text("No output yet")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }

                    ScrollView {
                        Text(model.output.isEmpty ? "Operation output will appear here." : model.output)
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundStyle(model.output.isEmpty ? Color.secondary : Color.primary)
                            .frame(maxWidth: .infinity, minHeight: 180, alignment: .topLeading)
                            .textSelection(.enabled)
                            .padding(12)
                    }
                    .frame(minHeight: 200, maxHeight: .infinity)
                    .background(Color.black.opacity(0.035), in: RoundedRectangle(cornerRadius: 9))
                }
            }
            .frame(maxHeight: .infinity)
        }
        .padding(24)
    }
}

private enum ManagerSection: String, CaseIterable {
    case services
    case catalog
    case activity
}

private struct PageHeading<Actions: View>: View {
    let title: String
    let subtitle: String
    let actions: Actions

    init(title: String, subtitle: String, @ViewBuilder actions: () -> Actions) {
        self.title = title
        self.subtitle = subtitle
        self.actions = actions()
    }

    var body: some View {
        HStack(alignment: .center, spacing: 20) {
            VStack(alignment: .leading, spacing: 5) {
                Text(title)
                    .font(.system(size: 27, weight: .bold, design: .rounded))
                Text(subtitle)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            actions
        }
        .padding(.bottom, 2)
    }
}

private struct Panel<Content: View>: View {
    let content: Content

    init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        content
            .padding(17)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 13, style: .continuous)
                    .fill(Color(nsColor: .controlBackgroundColor))
            )
            .overlay {
                RoundedRectangle(cornerRadius: 13, style: .continuous)
                    .stroke(Color.primary.opacity(0.07), lineWidth: 1)
            }
    }
}

private struct ServiceCard: View {
    let service: ManagedService
    let isBusy: Bool
    let onAction: (ServiceAction) -> Void
    let onInspect: () -> Void
    let onLogs: () -> Void

    var body: some View {
        Panel {
            VStack(alignment: .leading, spacing: 14) {
                HStack(alignment: .top, spacing: 12) {
                    VStack(alignment: .leading, spacing: 5) {
                        Text(service.name)
                            .font(.headline)
                        Text(service.id)
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 8)
                    Button(action: onLogs) {
                        Label("Logs", systemImage: "doc.text")
                    }
                    .buttonStyle(.borderless)
                    .disabled(isBusy)
                    Button(action: onInspect) {
                        Label("Details", systemImage: "list.bullet.rectangle")
                    }
                    .buttonStyle(.borderless)
                    .disabled(isBusy)
                }

                HStack(spacing: 8) {
                    StatusBadge(
                        title: service.runtimeUnknown ? "Runtime unknown" : service.running == true ? "Process detected" : "Stopped",
                        symbol: service.runtimeUnknown ? "questionmark.circle" : service.running == true ? "waveform.path" : "stop.circle",
                        tint: service.runtimeUnknown ? .gray : service.running == true ? .green : .gray
                    )
                    StatusBadge(
                        title: service.registrationUnknown ? "Registration unknown" : service.registered == true ? "Registered" : "Not registered",
                        symbol: service.registrationUnknown ? "questionmark.circle" : service.registered == true ? "checkmark.circle.fill" : "minus.circle",
                        tint: service.registrationUnknown ? .gray : service.registered == true ? .blue : .gray
                    )
                    if let pid = service.pid {
                        Text("PID \(pid)")
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                    }
                    if let user = service.user, !user.isEmpty {
                        Text("User: \(user)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 0)
                }

                HStack(spacing: 8) {
                    ForEach([ServiceAction.run, .start, .stop, .restart, .uninstall], id: \.self) { action in
                        Button {
                            onAction(action)
                        } label: {
                            Label(action.title, systemImage: action.symbol)
                        }
                        .help(service.isCerbos ? "Cerbos lifecycle actions are disabled in this app." : action.helpText)
                        .disabled(isBusy || service.isCerbos)
                    }
                    Spacer(minLength: 0)
                }

                HStack(spacing: 10) {
                    Label(
                        service.registered == true ? "Starts automatically at login" :
                            service.registered == false ? "Does not start automatically at login" :
                            "Login-start status unknown",
                        systemImage: service.registered == true ? "arrow.clockwise.circle.fill" :
                            service.registered == false ? "arrow.clockwise.circle" : "questionmark.circle"
                    )
                    .font(.caption)
                    .foregroundStyle(service.registered == nil ? Color.orange : Color.secondary)
                    Spacer(minLength: 0)
                    Button {
                        guard let registered = service.registered else { return }
                        onAction(registered ? .disableAtLogin : .enableAtLogin)
                    } label: {
                        Label(
                            service.registered == true ? "Disable Login Start" : "Enable Login Start",
                            systemImage: service.registered == true ? "arrow.clockwise.circle" : "arrow.clockwise.circle.fill"
                        )
                    }
                    .help(service.registered == true && service.running == nil
                        ? "Running state is unknown; refresh before disabling login start."
                        : "Choose whether Homebrew starts this service at user login.")
                    .disabled(
                        isBusy || service.isCerbos || service.registered == nil ||
                            (service.registered == true && service.running == nil)
                    )
                }

                if service.isCerbos {
                    Label(
                        "Use the dedicated Cerbos controls below for its login service and network-safety confirmation.",
                        systemImage: "lock.fill"
                    )
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
                    Text("Cerbos defaults to HTTP :3592 and gRPC :3593 on all interfaces.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }

                if !service.status.isEmpty {
                    Text("Homebrew status: \(service.status)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                if service.running == true {
                    Text("A detected process does not confirm the service is ready to accept requests.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }
}

private extension ManagedService {
    var isCerbos: Bool {
        name.split(separator: "/").last?.lowercased() == "cerbos"
    }

    var runtimeUnknown: Bool {
        running == nil
    }

    var registrationUnknown: Bool {
        registered == nil
    }
}

private extension CatalogItem {
    var isCerbos: Bool {
        formula.split(separator: "/").last?.lowercased() == "cerbos"
    }
}

private struct CerbosStatusPanel: View {
    let status: CerbosService.Status?
    let isBusy: Bool
    let onInstall: () -> Void
    let onStart: (String) -> Void
    let onStop: () -> Void

    private var isInstalled: Bool {
        status?.installed == true
    }

    var body: some View {
        Panel {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Label("Cerbos", systemImage: "network")
                        .font(.subheadline.weight(.semibold))
                    Spacer()
                    StatusBadge(
                        title: status == nil ? "Status unknown" : isInstalled ? "Installed" : "Not installed",
                        symbol: status == nil ? "questionmark.circle" : isInstalled ? "checkmark.circle.fill" : "minus.circle",
                        tint: isInstalled ? .green : .gray
                    )
                }

                HStack(spacing: 8) {
                    cerbosRunningBadge
                    cerbosRegistrationBadge
                    if let status {
                        StatusBadge(
                            title: status.loginEnabled ? "Login start enabled" : "Login start disabled",
                            symbol: status.loginEnabled ? "arrow.clockwise.circle.fill" : "arrow.clockwise.circle",
                            tint: status.loginEnabled ? .blue : .gray
                        )
                    }
                }

                Text("Cerbos serves HTTP on port 3592 and gRPC on port 3593, bound to all network interfaces by default. Review network exposure and use only policy data you supply.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                Text("Process detection does not confirm readiness. Starting is login-only and requires selecting an existing policy directory.")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                if let detail = status?.detail, !detail.isEmpty {
                    Text(detail)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                } else if status == nil {
                    Text("Refresh to check Cerbos installation and lifecycle status.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                HStack(spacing: 8) {
                    Button {
                        onInstall()
                    } label: {
                        Label("Review & Install Cerbos", systemImage: "arrow.down.to.line")
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(isBusy || isInstalled)

                    Button {
                        choosePolicyDirectory()
                    } label: {
                        Label("Start at Login…", systemImage: "play.fill")
                    }
                    .disabled(isBusy || !isInstalled || status?.registered != false || status?.loginEnabled != false)

                    Button(role: .destructive) {
                        onStop()
                    } label: {
                        Label("Stop", systemImage: "stop.fill")
                    }
                    .disabled(isBusy || status?.registered != true || status?.loginEnabled != true)
                }

                if status?.registered == nil && isInstalled {
                    Text("Cannot verify registration; refresh before starting or stopping Cerbos.")
                        .font(.caption)
                        .foregroundStyle(.orange)
                }
            }
        }
    }

    @ViewBuilder
    private var cerbosRunningBadge: some View {
        if let running = status?.running {
            StatusBadge(
                title: running ? "Process detected" : "Stopped",
                symbol: running ? "waveform.path" : "stop.circle",
                tint: running ? .green : .gray
            )
        } else {
            StatusBadge(title: "Runtime unknown", symbol: "questionmark.circle", tint: .gray)
        }
    }

    @ViewBuilder
    private var cerbosRegistrationBadge: some View {
        if let registered = status?.registered {
            StatusBadge(
                title: registered ? "Registered" : "Not registered",
                symbol: registered ? "checkmark.circle.fill" : "minus.circle",
                tint: registered ? .blue : .gray
            )
        } else {
            StatusBadge(title: "Registration unknown", symbol: "questionmark.circle", tint: .gray)
        }
    }

    private func choosePolicyDirectory() {
        let panel = NSOpenPanel()
        panel.title = "Select Cerbos Policy Directory"
        panel.message = "Choose an existing directory containing the Cerbos policy data you want to use."
        panel.prompt = "Use Directory"
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false

        guard panel.runModal() == .OK, let url = panel.url else { return }
        onStart(url.standardizedFileURL.path)
    }
}

private struct TemporalStatusPanel: View {
    let status: TemporalService.Status?
    let isBusy: Bool
    let onInstall: () -> Void
    let onStart: () -> Void
    let onStop: () -> Void

    var body: some View {
        Panel {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Label("Temporal", systemImage: "point.3.connected.trianglepath.dotted")
                        .font(.subheadline.weight(.semibold))
                    Spacer()
                    StatusBadge(
                        title: status == nil ? "Status unknown" : status?.installed == true ? "Installed" : "Not installed",
                        symbol: status == nil ? "questionmark.circle" : status?.installed == true ? "checkmark.circle.fill" : "minus.circle",
                        tint: status?.installed == true ? .green : .gray
                    )
                    if let status {
                        StatusBadge(
                            title: status.running ? "Process detected" : "Stopped",
                            symbol: status.running ? "waveform.path" : "stop.circle",
                            tint: status.running ? .green : .gray
                        )
                    } else {
                        StatusBadge(title: "Runtime unknown", symbol: "questionmark.circle", tint: .gray)
                    }
                }

                Text("The Temporal dev server and Web UI bind only to this Mac (127.0.0.1). Server: port 7233. Web UI: port 8233. Running is not a readiness check.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                Text("This is an app-session development server, not a production or login service. It stops when the app exits.")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                HStack(spacing: 8) {
                    Button(action: onInstall) {
                        Label("Install Temporal CLI", systemImage: "arrow.down.to.line")
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(isBusy || status?.installed == true)

                    Button(action: onStart) {
                        Label("Start Dev Server", systemImage: "play.fill")
                    }
                    .disabled(isBusy || status?.installed != true || status?.running == true)

                    Button(role: .destructive, action: onStop) {
                        Label("Stop", systemImage: "stop.fill")
                    }
                    .disabled(isBusy || status?.running != true)

                    Button {
                        if let url = URL(string: TemporalService.webUIAddress) {
                            NSWorkspace.shared.open(url)
                        }
                    } label: {
                        Label("Open Web UI", systemImage: "arrow.up.right.square")
                    }
                    .disabled(status?.running != true)
                }

                if status == nil {
                    Text("Refresh to check Temporal CLI installation.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }
}

private extension ServiceAction {
    var title: String {
        switch self {
        case .run: "Run"
        case .start: "Start"
        case .stop: "Stop"
        case .restart: "Restart"
        case .enableAtLogin: "Enable Login Start"
        case .disableAtLogin: "Disable Login Start"
        case .uninstall: "Uninstall"
        }
    }

    var symbol: String {
        switch self {
        case .run: "play.fill"
        case .start: "bolt.fill"
        case .stop: "stop.fill"
        case .restart: "arrow.clockwise"
        case .enableAtLogin: "arrow.clockwise.circle.fill"
        case .disableAtLogin: "arrow.clockwise.circle"
        case .uninstall: "trash"
        }
    }

    var helpText: String {
        switch self {
        case .run: "Run this service"
        case .start: "Start this service"
        case .stop: "Stop this service"
        case .restart: "Restart this service; this may enable automatic startup"
        case .enableAtLogin: "Restart this service and enable automatic startup at user login"
        case .disableAtLogin: "Disable login startup; a running service will be restarted without registration"
        case .uninstall: "Uninstall this Homebrew formula"
        }
    }
}

private struct StatusBadge: View {
    let title: String
    let symbol: String
    let tint: Color

    var body: some View {
        Label(title, systemImage: symbol)
            .font(.caption.weight(.medium))
            .foregroundStyle(tint)
            .padding(.horizontal, 9)
            .padding(.vertical, 5)
            .background(tint.opacity(0.1), in: Capsule())
    }
}

private struct CatalogCard: View {
    let item: CatalogItem
    let isBusy: Bool
    let showsServiceWarning: Bool
    let isCerbos: Bool
    let onInstall: () -> Void

    var body: some View {
        Panel {
            VStack(alignment: .leading, spacing: 11) {
                HStack(alignment: .top, spacing: 14) {
                    VStack(alignment: .leading, spacing: 5) {
                        Text(item.name)
                            .font(.headline)
                        Text(item.description)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 8)
                    Button(action: onInstall) {
                        Label(isCerbos ? "Review & Install" : "Install", systemImage: "arrow.down.to.line")
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(isBusy)
                }

                Text("Formula: \(item.formula)")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(.secondary)

                if let note = item.note, !note.isEmpty {
                    Label(note, systemImage: "exclamationmark.circle")
                        .font(.caption)
                        .foregroundStyle(.orange)
                        .fixedSize(horizontal: false, vertical: true)
                }

                if showsServiceWarning {
                    Label("This formula may not provide a service.", systemImage: "info.circle")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                if isCerbos {
                    Label("Official Cerbos cask; installation requires a separate trust confirmation.", systemImage: "checkmark.seal")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }
}

private struct EmptyState: View {
    let symbol: String
    let title: String
    let message: String

    var body: some View {
        VStack(spacing: 9) {
            Image(systemName: symbol)
                .font(.system(size: 29))
                .foregroundStyle(.secondary)
                .padding(.bottom, 3)
            Text(title)
                .font(.headline)
            Text(message)
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 420)
        }
        .frame(maxWidth: .infinity, minHeight: 170)
    }
}

private struct ErrorBanner: View {
    let message: String
    let onDismiss: () -> Void

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.red)
                .padding(.top, 1)
            VStack(alignment: .leading, spacing: 3) {
                Text("Operation failed")
                    .font(.subheadline.weight(.semibold))
                Text(message)
                    .font(.caption)
                    .textSelection(.enabled)
            }
            Spacer(minLength: 8)
            Button("Dismiss", action: onDismiss)
                .buttonStyle(.borderless)
        }
        .padding(13)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.red.opacity(0.08), in: RoundedRectangle(cornerRadius: 10))
        .overlay {
            RoundedRectangle(cornerRadius: 10)
                .stroke(.red.opacity(0.18), lineWidth: 1)
        }
    }
}

private struct ServiceDetailSheet: View {
    let detail: ServiceDetail?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text(detail?.title ?? "Service details")
                    .font(.title2.weight(.semibold))
                Spacer()
                Button("Done") {
                    dismiss()
                }
                .keyboardShortcut(.defaultAction)
            }

            if let detail {
                if detail.lines.isEmpty {
                    EmptyState(
                        symbol: "list.bullet.rectangle",
                        title: "No additional details",
                        message: "There is no further service information to display."
                    )
                } else {
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 8) {
                            ForEach(Array(detail.lines.enumerated()), id: \.offset) { entry in
                                Text(entry.element)
                                    .font(.system(size: 12, design: .monospaced))
                                    .textSelection(.enabled)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .padding(9)
                                    .background(Color.primary.opacity(0.035), in: RoundedRectangle(cornerRadius: 7))
                            }
                        }
                    }
                }
            } else {
                VStack(spacing: 10) {
                    ProgressView()
                    Text("Loading service details…")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding(22)
        .frame(minWidth: 500, minHeight: 340)
    }
}
