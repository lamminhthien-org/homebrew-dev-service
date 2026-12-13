import Combine
import Foundation

struct ManagedService: Identifiable, Hashable {
    let id: String
    let name: String
    let status: String
    let running: Bool?
    let registered: Bool?
    let pid: Int?
    let user: String?
    var logPath: String? = nil
    var errorLogPath: String? = nil
}

struct CatalogItem: Identifiable, Hashable {
    let id: String
    let name: String
    let description: String
    let formula: String
    let note: String?
}

struct ServiceDetail {
    let title: String
    let lines: [String]
}

struct ServiceLogs {
    let title: String
    let entries: [ServiceLogReader.Entry]
}

enum ServiceAction: String, CaseIterable {
    case run, start, stop, restart, enableAtLogin, disableAtLogin, uninstall
}

@MainActor
final class BrewManager: ObservableObject {
    @Published var brewPath: String?
    @Published var services: [ManagedService] = []
    @Published var catalog: [CatalogItem] = BrewBackend.catalog
    @Published var formulaSearchResults: [CatalogItem] = []
    @Published var cerbosStatus: CerbosService.Status?
    @Published var temporalStatus: TemporalService.Status?
    @Published var isBusy = false
    @Published var output = ""
    @Published var detail: ServiceDetail?
    @Published var logs: ServiceLogs?
    @Published var errorMessage: String?

    private let temporal = TemporalService.Controller()
    private var temporalPrefix: String?

    init() {
        temporal.onTermination = { [weak self] in
            guard let self else { return }
            self.temporalStatus = self.temporal.status(prefix: self.temporalPrefix)
        }
    }

    func refresh() {
        guard begin() else { return }
        Task {
            let result = await Task.detached { BrewBackend.refresh() }.value
            apply(result)
            output = result.message
            isBusy = false
        }
    }

    func installHomebrew() {
        guard begin() else { return }
        Task {
            let result = await Task.detached {
                BrewBackend.run("/usr/bin/osascript", [
                    "-e", #"tell application "Terminal" to activate"#,
                    "-e", #"tell application "Terminal" to do script "/usr/bin/env -u NONINTERACTIVE /bin/bash -c \"$(/usr/bin/curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)\"""#
                ])
            }.value
            if result.succeeded {
                output = "Requested the official Homebrew installer in Terminal. Follow its interactive prompts there; the app does not receive your password. Installation has not been verified. Refresh after it finishes."
            } else {
                errorMessage = "Could not launch the installer in Terminal. Check macOS Automation permission, or follow the official instructions at https://brew.sh/."
                output = errorMessage ?? ""
            }
            isBusy = false
        }
    }

    func perform(_ action: ServiceAction, on service: ManagedService) {
        guard !isBusy else { return }
        guard services.contains(service), BrewBackend.safeName(service.name) else {
            errorMessage = "Service is no longer in the current list. Refresh and try again."
            return
        }
        guard let path = brewPath else {
            errorMessage = "Homebrew was not found. Refresh and try again."
            return
        }
        let commands: [[String]]
        if action == .enableAtLogin || action == .disableAtLogin {
            let enabling = action == .enableAtLogin
            guard let registered = service.registered else {
                errorMessage = "Login registration is unknown. Refresh before changing it."
                return
            }
            guard registered != enabling else {
                errorMessage = "Login registration has changed. Refresh before trying again."
                return
            }
            guard let planned = BrewBackend.loginArguments(
                enabled: enabling,
                running: service.running,
                serviceName: service.name
            ) else {
                errorMessage = "The running state is unknown. Refresh before disabling login start."
                return
            }
            commands = planned
        } else {
            commands = [BrewBackend.arguments(for: action, serviceName: service.name)]
        }
        guard begin() else { return }
        Task {
            let execution = await Task.detached {
                var result = BrewBackend.Result(stdout: "", stderr: "", exitCode: nil, launchError: true)
                var completedCommands = 0
                for arguments in commands {
                    result = BrewBackend.run(path, arguments)
                    guard result.succeeded else { break }
                    completedCommands += 1
                }
                return (result, completedCommands)
            }.value
            let snapshot = await Task.detached { BrewBackend.refresh() }.value
            apply(snapshot)
            if execution.0.succeeded {
                let description = action == .enableAtLogin ? "enabled login start for" :
                    action == .disableAtLogin ? "disabled login start for" : "\(action.rawValue) for"
                output = "Homebrew \(description) \(service.name). " + snapshot.message
            } else {
                let description = action == .enableAtLogin ? "enable login start for" :
                    action == .disableAtLogin ? "disable login start for" : action.rawValue
                let partialFailure = action == .disableAtLogin && execution.1 > 0
                    ? " The service was unregistered but could not be started without login registration."
                    : ""
                errorMessage = execution.0.failureMessage(action: "Homebrew could not \(description) \(service.name)") + partialFailure
                output = errorMessage ?? ""
            }
            isBusy = false
        }
    }

    func install(_ item: CatalogItem) {
        guard !isBusy else { return }
        guard let selected = (BrewBackend.catalog + formulaSearchResults).first(where: { $0 == item }),
              BrewBackend.safeName(selected.formula) else {
            errorMessage = "Select a current catalog or search result."
            return
        }
        guard selected.formula.split(separator: "/").last?.lowercased() != "cerbos" else {
            errorMessage = "Cerbos requires explicit confirmation of the official cerbos/tap/cerbos cask source."
            return
        }
        guard let path = brewPath else {
            errorMessage = "Homebrew was not found. Refresh and try again."
            return
        }
        guard begin() else { return }
        Task {
            let result = await Task.detached {
                BrewBackend.run(path, ["install", "--formula", selected.formula])
            }.value
            let snapshot = await Task.detached { BrewBackend.refresh() }.value
            apply(snapshot)
            if result.succeeded {
                output = "Homebrew installed \(selected.formula). " + snapshot.message
            } else {
                errorMessage = result.failureMessage(action: "Homebrew could not install \(selected.formula)")
                output = errorMessage ?? ""
            }
            isBusy = false
        }
    }

    func installTemporal() {
        guard let item = BrewBackend.catalog.first(where: { $0.id == "temporal" }) else {
            errorMessage = "The Temporal catalog entry is unavailable."
            return
        }
        install(item)
    }

    func startTemporal() {
        guard !isBusy else { return }
        guard let path = brewPath else {
            errorMessage = "Homebrew was not found. Refresh and try again."
            return
        }
        guard begin() else { return }
        Task {
            let prefix = await Task.detached {
                let result = BrewBackend.run(path, ["--prefix"])
                return result.succeeded ? BrewBackend.prefix(from: result.stdout) : nil
            }.value
            guard let prefix else {
                errorMessage = "Could not determine the Homebrew prefix."
                output = errorMessage ?? ""
                isBusy = false
                return
            }
            do {
                try temporal.start(prefix: prefix)
                temporalPrefix = prefix
                temporalStatus = temporal.status(prefix: prefix)
                output = "Temporal dev server started on 127.0.0.1:7233. Its Web UI is available at \(TemporalService.webUIAddress); readiness is not verified."
            } catch {
                errorMessage = error.localizedDescription
                output = errorMessage ?? ""
            }
            isBusy = false
        }
    }

    func stopTemporal() {
        guard !isBusy else { return }
        guard temporalStatus?.running == true else {
            errorMessage = "The app-managed Temporal dev server is not running."
            return
        }
        guard begin() else { return }
        temporal.stop()
        temporalStatus = temporal.status(prefix: temporalPrefix)
        output = "Temporal dev server stopped."
        isBusy = false
    }

    func installCerbos(confirmed: Bool) {
        guard !isBusy else { return }
        guard confirmed else {
            errorMessage = "Cerbos installation cancelled: trust confirmation is required for cerbos/tap/cerbos."
            return
        }
        guard let path = brewPath else {
            errorMessage = "Homebrew was not found. Refresh and try again."
            return
        }
        guard begin() else { return }
        Task {
            let outcome = await Task.detached {
                BrewBackend.installCerbos { arguments in
                    BrewBackend.run(path, arguments)
                }
            }.value
            let snapshot = await Task.detached { BrewBackend.refresh() }.value
            apply(snapshot)
            if outcome.result.succeeded {
                output = "Homebrew configured the cerbos/tap tap and installed the official cerbos/tap/cerbos cask. The tap remains configured. " + snapshot.message
            } else if outcome.tapSucceeded {
                errorMessage = outcome.result.failureMessage(action: "Homebrew could not install cerbos/tap/cerbos") + " The cerbos/tap tap remains configured."
                output = errorMessage ?? ""
            } else {
                errorMessage = outcome.result.failureMessage(action: "Homebrew could not configure cerbos/tap") + " The cask was not installed; check Homebrew's tap configuration for partial changes."
                output = errorMessage ?? ""
            }
            isBusy = false
        }
    }

    func searchFormulas(_ query: String) {
        guard !isBusy else { return }
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        formulaSearchResults = []
        guard query.count >= 2 else {
            errorMessage = nil
            output = "Enter at least two characters to search Homebrew formulae."
            return
        }
        guard query.count <= 80, BrewBackend.safeQuery(query) else {
            errorMessage = "Use letters, numbers, and formula name characters (@, ., _, +, -) only."
            return
        }
        guard let path = brewPath else {
            errorMessage = "Homebrew was not found. Refresh and try again."
            return
        }
        guard begin() else { return }
        Task {
            let result = await Task.detached {
                BrewBackend.run(path, ["search", "--formula", query])
            }.value
            if result.succeeded || result.stderr.contains("No formulae or casks found for") {
                formulaSearchResults = BrewBackend.searchResults(result.stdout)
                output = "Found \(formulaSearchResults.count) formulae. A formula may not provide a Homebrew service."
            } else {
                errorMessage = result.failureMessage(action: "Homebrew formula search failed")
                output = errorMessage ?? ""
            }
            isBusy = false
        }
    }

    func startCerbos(policyDirectory: String, confirmed: Bool) {
        guard !isBusy else { return }
        guard confirmed else {
            errorMessage = "Cerbos was not started: explicit confirmation of network exposure is required."
            return
        }
        guard let path = brewPath else {
            errorMessage = "Homebrew was not found. Refresh and try again."
            return
        }
        guard begin() else { return }
        Task {
            let failure: String? = await Task.detached {
                let result = BrewBackend.run(path, ["--prefix"])
                guard result.succeeded, let prefix = BrewBackend.prefix(from: result.stdout) else {
                    return "Could not determine the Homebrew prefix."
                }
                do {
                    try CerbosService.start(prefix: prefix, policyDirectory: policyDirectory, atLogin: true, confirmed: true)
                    return nil
                } catch let error as CerbosService.Failure {
                    return error.localizedDescription
                } catch {
                    return "Could not create the Cerbos login service."
                }
            }.value
            let snapshot = await Task.detached { BrewBackend.refresh() }.value
            apply(snapshot)
            if let failure {
                errorMessage = failure
                output = failure
            } else {
                output = "Cerbos login service registered. Running and readiness are not verified; after upgrading the cask, the service may need recreation. " + snapshot.message
            }
            isBusy = false
        }
    }

    func stopCerbos() {
        guard !isBusy else { return }
        guard begin() else { return }
        Task {
            let failure: String? = await Task.detached {
                do {
                    try CerbosService.stop()
                    return nil
                } catch let error as CerbosService.Failure {
                    return error.localizedDescription
                } catch {
                    return "Could not stop the dedicated Cerbos login service."
                }
            }.value
            let snapshot = await Task.detached { BrewBackend.refresh() }.value
            apply(snapshot)
            if let failure {
                errorMessage = failure
                output = failure
            } else {
                output = "Cerbos login service stopped and unregistered. " + snapshot.message
            }
            isBusy = false
        }
    }

    func inspect(_ service: ManagedService) {
        guard !isBusy else { return }
        guard services.contains(service) else {
            errorMessage = "Service is no longer in the current list. Refresh and try again."
            return
        }
        guard let path = brewPath else {
            errorMessage = "Homebrew was not found. Refresh and try again."
            return
        }
        guard begin() else { return }
        Task {
            let result = await Task.detached {
                let prefixResult = BrewBackend.run(path, ["--prefix"])
                guard prefixResult.succeeded,
                      let prefix = BrewBackend.prefix(from: prefixResult.stdout) else {
                    return ServiceDetail(title: service.name, lines: [
                        "Homebrew prefix could not be determined; configuration details unavailable.",
                        BrewBackend.listeningSockets(pid: service.pid)
                    ])
                }
                var lines = ServiceInspector.inspect(name: service.name, prefix: prefix)
                lines.append(BrewBackend.listeningSockets(pid: service.pid))
                return ServiceDetail(title: service.name, lines: lines)
            }.value
            detail = result
            output = "Details are best effort; a running process does not imply service readiness."
            isBusy = false
        }
    }

    func loadLogs(_ service: ManagedService) {
        guard !isBusy else { return }
        guard services.contains(service) else {
            errorMessage = "Service is no longer in the current list. Refresh and try again."
            return
        }
        guard begin() else { return }
        Task {
            let entries = await Task.detached {
                ServiceLogReader.read(logPath: service.logPath, errorLogPath: service.errorLogPath)
            }.value
            logs = ServiceLogs(title: service.name, entries: entries)
            isBusy = false
        }
    }

    private func begin() -> Bool {
        guard !isBusy else { return false }
        isBusy = true
        errorMessage = nil
        return true
    }

    private func apply(_ snapshot: BrewBackend.Snapshot) {
        brewPath = snapshot.path
        services = snapshot.services
        cerbosStatus = snapshot.cerbosStatus
        temporalPrefix = snapshot.prefix
        temporalStatus = temporal.status(prefix: snapshot.prefix)
        errorMessage = snapshot.error
    }
}

enum BrewBackend {
    static let catalog: [CatalogItem] = [
        .init(id: "postgresql", name: "PostgreSQL 17", description: "Relational database", formula: "postgresql@17", note: "Versioned formula; other PostgreSQL versions can conflict on port 5432 and require separate data directories. On a default Homebrew install, your macOS username is commonly the database role and database name, usually with no password; the postgres database is also available."),
        .init(id: "mysql", name: "MySQL", description: "Relational database", formula: "mysql", note: "May conflict with MariaDB on port 3306 and shared data directories. On a default Homebrew install, root is commonly available with no password; authentication can vary if the server was initialized differently."),
        .init(id: "mariadb", name: "MariaDB", description: "Relational database", formula: "mariadb", note: "May conflict with MySQL on port 3306 and shared data directories."),
        .init(id: "redis", name: "Redis", description: "In-memory data store", formula: "redis", note: "Default port 6379 can conflict with existing servers."),
        .init(id: "kafka", name: "Kafka", description: "Event streaming platform", formula: "kafka", note: "Configuration and initialization may be required; defaults can conflict with existing brokers."),
        .init(id: "minio", name: "MinIO", description: "Object storage server", formula: "minio", note: "Homebrew marks this formula deprecated, with a scheduled disable date of 2027-02-17. Availability may change."),
        .init(id: "temporal", name: "Temporal", description: "Workflow development server and Web UI", formula: "temporal", note: "The app starts the dev server on loopback ports 7233 (server) and 8233 (Web UI). It stops when the app exits; this is for local development, not production."),
        .init(id: "cerbos", name: "Cerbos", description: "Authorization service", formula: "cerbos", note: "Requires trust confirmation to add the persistent cerbos/tap Homebrew tap and install its cask. The tap can execute installation scripts; see https://github.com/cerbos/homebrew-tap.")
    ]

    struct Result {
        let stdout: String
        let stderr: String
        let exitCode: Int32?
        let launchError: Bool

        var succeeded: Bool { !launchError && exitCode == 0 }

        func failureMessage(action: String) -> String {
            let reason = launchError ? "The process could not be launched." : "Exit code: \(exitCode ?? -1)."
            return "\(action). \(reason) Command output is withheld because it may contain sensitive information; run the command in Terminal for diagnostics."
        }

    }

    static func installCerbos(execute: ([String]) -> Result) -> (result: Result, tapSucceeded: Bool) {
        let tap = execute(["tap", "cerbos/tap"])
        guard tap.succeeded else { return (tap, false) }
        return (execute(["install", "--cask", "cerbos/tap/cerbos"]), true)
    }

    struct Snapshot {
        let path: String?
        let prefix: String?
        let services: [ManagedService]
        let message: String
        let error: String?
        let cerbosStatus: CerbosService.Status?
    }

    static func safeName(_ name: String) -> Bool {
        let parts = name.split(separator: "/", omittingEmptySubsequences: false)
        return !parts.isEmpty && parts.count <= 3 && parts.allSatisfy { part in
            guard let first = part.unicodeScalars.first,
                  CharacterSet.alphanumerics.contains(first), first.isASCII,
                  part != ".", part != ".." else { return false }
            return part.unicodeScalars.allSatisfy {
                CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789@._+-").contains($0)
            }
        }
    }

    static func arguments(for action: ServiceAction, serviceName: String) -> [String] {
        switch action {
        case .uninstall:
            ["uninstall", "--formula", serviceName]
        case .run, .start, .stop, .restart:
            ["services", action.rawValue, serviceName]
        case .enableAtLogin:
            ["services", "restart", serviceName]
        case .disableAtLogin:
            ["services", "stop", serviceName]
        }
    }

    static func loginArguments(enabled: Bool, running: Bool?, serviceName: String) -> [[String]]? {
        if enabled {
            return [["services", "restart", serviceName]]
        }
        guard let running else { return nil }
        if running {
            return [
                ["services", "stop", serviceName],
                ["services", "run", serviceName]
            ]
        }
        return [["services", "stop", serviceName]]
    }

    static func safeQuery(_ query: String) -> Bool {
        !query.contains("/") && safeName(query)
    }

    static func searchResults(_ text: String) -> [CatalogItem] {
        var seen = Set<String>()
        return text.split(whereSeparator: \.isWhitespace).compactMap { token in
            let formula = String(token)
            guard safeName(formula), seen.insert(formula).inserted else { return nil }
            return CatalogItem(id: formula, name: formula, description: "Homebrew formula", formula: formula, note: "This formula may not provide a Homebrew service.")
        }
    }

    static func listeningSockets(pid: Int?) -> String {
        guard let pid = pid, pid > 0 else {
            return "Listening sockets observed: unknown (no process ID reported)."
        }
        let result = run("/usr/sbin/lsof", ["-nP", "-a", "-p", String(pid), "-iTCP", "-sTCP:LISTEN", "-F", "n"])
        guard result.succeeded else {
            return "Listening sockets observed: unknown (none found, lsof unavailable, or insufficient permission)."
        }
        let ports = Set(result.stdout.split(separator: "\n").compactMap { line -> Int? in
            guard line.first == "n", let colon = line.lastIndex(of: ":") else { return nil }
            let value = line[line.index(after: colon)...]
            guard !value.isEmpty, value.allSatisfy(\.isNumber), let port = Int(value), (1...65535).contains(port) else { return nil }
            return port
        })
        guard !ports.isEmpty else {
            return "Listening sockets observed: unknown (no TCP listening ports could be parsed)."
        }
        return "Listening sockets observed for reported PID (TCP ports): \(ports.sorted().map(String.init).joined(separator: ", "))."
    }

    static func prefix(from text: String) -> String? {
        let value = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard value.hasPrefix("/"), !value.contains("\n"), !value.contains("\r") else { return nil }
        return value
    }

    static func locate() -> String? {
        let paths = (ProcessInfo.processInfo.environment["PATH"] ?? "")
            .split(separator: ":", omittingEmptySubsequences: true)
            .map { String($0) + "/brew" } + ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        return paths.first { path in
            guard path.hasPrefix("/"), FileManager.default.isExecutableFile(atPath: path) else { return false }
            let result = run(path, ["--prefix"])
            return result.succeeded && prefix(from: result.stdout) != nil
        }
    }

    static func refresh() -> Snapshot {
        guard let path = locate() else {
            return Snapshot(path: nil, prefix: nil, services: [], message: "Homebrew was not found.", error: "Homebrew was not found. Open the official installation page to install it.", cerbosStatus: nil)
        }
        let prefixResult = run(path, ["--prefix"])
        let homebrewPrefix = prefixResult.succeeded ? prefix(from: prefixResult.stdout) : nil
        let cerbosStatus = homebrewPrefix.map { CerbosService.status(prefix: $0) }
        let list = run(path, ["services", "list", "--json"])
        guard list.succeeded, let rows = jsonRows(list.stdout) else {
            return Snapshot(path: path, prefix: homebrewPrefix, services: [], message: "Could not load services.", error: list.succeeded ? "Homebrew returned an unrecognized services list." : list.failureMessage(action: "Could not load Homebrew services"), cerbosStatus: cerbosStatus)
        }
        let names = rows.compactMap { $0["name"] as? String }.filter(safeName)
        let info = names.isEmpty ? nil : run(path, ["services", "info", "--all", "--json"])
        var infoRows = info.flatMap { $0.succeeded ? jsonRows($0.stdout) : nil }
        let usedFallback = infoRows == nil && !names.isEmpty
        if infoRows == nil && !names.isEmpty {
            var fallback: [[String: Any]] = []
            for start in stride(from: 0, to: names.count, by: 50) {
                let batch = Array(names[start..<min(start + 50, names.count)])
                let result = run(path, ["services", "info", "--json"] + batch)
                if result.succeeded, let rows = jsonRows(result.stdout) {
                    fallback.append(contentsOf: rows)
                }
            }
            infoRows = fallback
        }
        var details: [String: [String: Any]] = [:]
        for row in infoRows ?? [] {
            if let name = row["name"] as? String { details[name] = row }
        }
        var seen = Set<String>()
        let services = rows.compactMap { row -> ManagedService? in
            guard let name = row["name"] as? String, safeName(name), seen.insert(name).inserted else { return nil }
            return service(name: name, row: row, extra: details[name] ?? [:])
        }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        let fallbackMessage = usedFallback ? " Bulk service details unavailable; using per-batch details or list data where available." : ""
        return Snapshot(path: path, prefix: homebrewPrefix, services: services, message: "Refreshed current-user Homebrew services. Root services and readiness are not checked." + fallbackMessage, error: nil, cerbosStatus: cerbosStatus)
    }

    static func service(name: String, row: [String: Any], extra: [String: Any]) -> ManagedService? {
        let user = (extra["user"] as? String) ?? (row["user"] as? String)
        // Root services are outside the current-user scope and are not reported here.
        guard user != "root" else { return nil }
        let running = (extra["running"] as? Bool) ?? (row["running"] as? Bool)
        let registered = (extra["registered"] as? Bool) ?? (row["registered"] as? Bool)
        let pid = (extra["pid"] as? Int) ?? (row["pid"] as? Int)
        let rawStatus = (extra["status"] as? String) ?? (row["status"] as? String) ?? "unknown"
        var notes: [String] = []
        if running == nil { notes.append("running unknown") }
        if registered == nil { notes.append("registration unknown") }
        if running == true { notes.append("readiness not checked") }
        let status = notes.isEmpty ? rawStatus : "\(rawStatus) (\(notes.joined(separator: "; ")))"
        return ManagedService(id: name, name: name, status: status, running: running, registered: registered, pid: pid, user: user,
                              logPath: (extra["log_path"] as? String) ?? (row["log_path"] as? String),
                              errorLogPath: (extra["error_log_path"] as? String) ?? (row["error_log_path"] as? String))
    }

    static func jsonRows(_ text: String) -> [[String: Any]]? {
        guard let data = text.data(using: .utf8),
              let value = try? JSONSerialization.jsonObject(with: data) else { return nil }
        if let rows = value as? [[String: Any]] { return rows }
        if let row = value as? [String: Any] { return [row] }
        return nil
    }

    static func run(_ executable: String, _ arguments: [String]) -> Result {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = arguments
        var environment = ProcessInfo.processInfo.environment
        environment["NONINTERACTIVE"] = "1"
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        let stdout = Pipe()
        let stderr = Pipe()
        process.standardOutput = stdout
        process.standardError = stderr
        do {
            try process.run()
        } catch {
            return Result(stdout: "", stderr: "", exitCode: nil, launchError: true)
        }
        // Drain both streams concurrently so a full pipe cannot deadlock the child.
        let group = DispatchGroup()
        let outBuffer = DataBuffer()
        let errBuffer = DataBuffer()
        group.enter()
        DispatchQueue.global(qos: .utility).async {
            outBuffer.data = stdout.fileHandleForReading.readDataToEndOfFile()
            group.leave()
        }
        group.enter()
        DispatchQueue.global(qos: .utility).async {
            errBuffer.data = stderr.fileHandleForReading.readDataToEndOfFile()
            group.leave()
        }
        process.waitUntilExit()
        group.wait()
        return Result(
            stdout: String(decoding: outBuffer.data, as: UTF8.self),
            stderr: String(decoding: errBuffer.data, as: UTF8.self),
            exitCode: process.terminationStatus,
            launchError: false
        )
    }

    private final class DataBuffer: @unchecked Sendable {
        var data = Data()
    }
}
