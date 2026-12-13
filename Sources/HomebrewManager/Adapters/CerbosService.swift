import Darwin
import Foundation

/// A separate per-user launch agent; this never controls Homebrew services.
enum CerbosService {
    static let label = "dev.homebrewservicemanager.cerbos"
    static let networkWarning = "Cerbos defaults to HTTP port 3592 and gRPC port 3593 on all network interfaces. Starting it may expose the service to your network."

    struct Status {
        let installed: Bool
        let registered: Bool?
        let running: Bool?
        let loginEnabled: Bool
        let detail: String
    }

    static func status(prefix: String) -> Status {
        adapter.status(prefix: prefix)
    }

    static func start(prefix: String, policyDirectory: String, atLogin: Bool, confirmed: Bool) throws {
        try adapter.start(prefix: prefix, policyDirectory: policyDirectory, atLogin: atLogin, confirmed: confirmed)
    }

    static func stop() throws {
        try adapter.stop()
    }

    private static var adapter: Adapter {
        Adapter(home: FileManager.default.homeDirectoryForCurrentUser, uid: getuid(), run: launchctl)
    }

    struct Failure: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    struct CommandResult {
        let code: Int32
        let output: String
    }

    struct Adapter {
        let home: URL
        let uid: uid_t
        let run: ([String]) throws -> CommandResult
        private let fm = FileManager.default

        private var agentDirectory: URL { home.appendingPathComponent("Library/LaunchAgents", isDirectory: true) }
        private var stateDirectory: URL { home.appendingPathComponent("Library/Application Support/HomebrewServiceManager", isDirectory: true) }
        private var plist: URL { agentDirectory.appendingPathComponent("\(CerbosService.label).plist") }
        private var receipt: URL { stateDirectory.appendingPathComponent("cerbos-launch-agent.receipt") }
        private var target: String { "gui/\(uid)/\(CerbosService.label)" }

        func status(prefix: String) -> Status {
            let installed = (try? binary(prefix: prefix)) != nil
            guard fm.fileExists(atPath: receipt.path) || fm.fileExists(atPath: plist.path) else {
                return Status(installed: installed, registered: false, running: nil, loginEnabled: false,
                              detail: "No app-owned Cerbos launch agent was found. Other Cerbos processes are not checked.")
            }
            guard (try? ownedPlist()) != nil else {
                return Status(installed: installed, registered: nil, running: nil, loginEnabled: false,
                              detail: "The Cerbos launch agent or ownership receipt conflicts with another file; no changes were made.")
            }
            do {
                let result = try run(["print", target])
                if result.code == 0 && matchesLoadedPath(result.output) {
                    return Status(installed: installed, registered: true, running: nil, loginEnabled: true,
                                  detail: "App-owned launch agent registered for login. Running state and readiness are not verified.")
                }
                return Status(installed: installed, registered: nil, running: nil, loginEnabled: true,
                              detail: "App-owned login agent exists, but its registration could not be verified.")
            } catch {
                return Status(installed: installed, registered: nil, running: nil, loginEnabled: true,
                              detail: "Could not query launchd; registration and readiness are unknown.")
            }
        }

        func start(prefix: String, policyDirectory: String, atLogin: Bool, confirmed: Bool) throws {
            guard confirmed else { throw Failure(message: "Starting Cerbos requires explicit confirmation of its network exposure.") }
            guard atLogin else { throw Failure(message: "Run-only Cerbos is not supported; only an explicit launch-at-login action is available.") }
            let executable = try binary(prefix: prefix)
            guard policyDirectory.hasPrefix("/"), !policyDirectory.contains("\0") else {
                throw Failure(message: "Select an existing absolute Cerbos policy directory.")
            }
            var isDirectory: ObjCBool = false
            guard fm.fileExists(atPath: policyDirectory, isDirectory: &isDirectory), isDirectory.boolValue,
                  fm.isReadableFile(atPath: policyDirectory) else {
                throw Failure(message: "The selected Cerbos policy directory is not readable.")
            }
            let policyPath = URL(fileURLWithPath: policyDirectory).standardizedFileURL.resolvingSymlinksInPath().path
            let token = UUID().uuidString
            let content: [String: Any] = [
                "Label": CerbosService.label,
                "ProgramArguments": [executable, "server", "--set=storage.disk.directory=\(policyPath)"],
                "RunAtLoad": true,
                "EnvironmentVariables": ["HOMEBREW_SERVICE_MANAGER_CERBOS_TOKEN": token]
            ]
            let data = try PropertyListSerialization.data(fromPropertyList: content, format: .xml, options: 0)
            try fm.createDirectory(at: agentDirectory, withIntermediateDirectories: true)
            try fm.createDirectory(at: stateDirectory, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            // Never replace an existing plist or receipt, including stale app-owned files.
            try createExclusive(plist, data: data)
            do {
                try createExclusive(receipt, data: data)
            } catch {
                guard removeIfUnchanged(plist, data: data) else {
                    throw Failure(message: "Could not create the ownership receipt or remove the newly created launch agent. Inspect \(plist.path); it may start at login.")
                }
                throw error
            }
            do {
                let result = try run(["bootstrap", "gui/\(uid)", plist.path])
                guard result.code == 0 else {
                    throw Failure(message: "launchctl could not register Cerbos (exit \(result.code)); an existing job may already use this label.")
                }
            } catch {
                guard removeIfUnchanged(plist, data: data) else {
                    throw Failure(message: "Cerbos registration failed and the new launch agent could not be removed. Inspect \(plist.path); it may start at login.")
                }
                guard removeIfUnchanged(receipt, data: data) else {
                    throw Failure(message: "Cerbos registration failed and its ownership receipt could not be removed.")
                }
                throw error
            }
        }

        func stop() throws {
            let data = try ownedPlist()
            let result = try run(["print", target])
            guard result.code == 0, matchesLoadedPath(result.output) else {
                throw Failure(message: "Cannot verify the loaded Cerbos job belongs to this app; nothing was stopped or removed.")
            }
            let stopped = try run(["bootout", target])
            guard stopped.code == 0 else {
                throw Failure(message: "launchctl could not unregister the app-owned Cerbos job (exit \(stopped.code)).")
            }
            guard (try? Data(contentsOf: plist)) == data, (try? Data(contentsOf: receipt)) == data else {
                throw Failure(message: "Cerbos was unregistered, but its files changed and were not removed.")
            }
            try fm.removeItem(at: plist)
            try fm.removeItem(at: receipt)
        }

        private func binary(prefix: String) throws -> String {
            guard prefix.hasPrefix("/"), !prefix.contains("\0") else {
                throw Failure(message: "The Homebrew prefix is invalid.")
            }
            let root = URL(fileURLWithPath: prefix, isDirectory: true).standardizedFileURL.resolvingSymlinksInPath().path
            let candidate = URL(fileURLWithPath: root, isDirectory: true).appendingPathComponent("bin/cerbos")
            let resolved = candidate.resolvingSymlinksInPath().standardizedFileURL.path
            var isDirectory: ObjCBool = false
            guard root != "/", resolved.hasPrefix(root + "/"),
                  fm.fileExists(atPath: resolved, isDirectory: &isDirectory), !isDirectory.boolValue,
                  fm.isExecutableFile(atPath: resolved) else {
                throw Failure(message: "An executable Cerbos binary was not found inside the Homebrew prefix.")
            }
            return resolved
        }

        private func ownedPlist() throws -> Data {
            guard isOwnedRegularFile(plist), isOwnedRegularFile(receipt),
                  let data = try? Data(contentsOf: plist),
                  let saved = try? Data(contentsOf: receipt), data == saved,
                  let object = try? PropertyListSerialization.propertyList(from: data, format: nil),
                  let dictionary = object as? [String: Any],
                  dictionary["Label"] as? String == CerbosService.label,
                  let environment = dictionary["EnvironmentVariables"] as? [String: String],
                  let token = environment["HOMEBREW_SERVICE_MANAGER_CERBOS_TOKEN"], UUID(uuidString: token) != nil else {
                throw Failure(message: "No verifiable app-owned Cerbos launch agent was found; nothing was changed.")
            }
            return data
        }

        private func isOwnedRegularFile(_ url: URL) -> Bool {
            var info = stat()
            return lstat(url.path, &info) == 0 && (info.st_mode & S_IFMT) == S_IFREG &&
                info.st_uid == uid && info.st_nlink == 1
        }

        private func matchesLoadedPath(_ output: String) -> Bool {
            output.split(separator: "\n").contains {
                $0.trimmingCharacters(in: .whitespaces) == "path = \(plist.path)"
            }
        }

        private func createExclusive(_ url: URL, data: Data) throws {
            let fd = open(url.path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
            guard fd >= 0 else {
                throw Failure(message: "Cannot create \(url.lastPathComponent); it may already exist or be inaccessible. No existing file was overwritten.")
            }
            let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
            do {
                try handle.write(contentsOf: data)
                try handle.close()
            } catch {
                try? handle.close()
                // This path was created exclusively by this invocation.
                try? fm.removeItem(at: url)
                throw Failure(message: "Could not write \(url.lastPathComponent).")
            }
        }

        private func removeIfUnchanged(_ url: URL, data: Data) -> Bool {
            guard isOwnedRegularFile(url), (try? Data(contentsOf: url)) == data else { return false }
            do {
                try fm.removeItem(at: url)
                return true
            } catch {
                return false
            }
        }
    }

    private static func launchctl(_ arguments: [String]) throws -> CommandResult {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/launchctl")
        process.arguments = arguments
        process.standardInput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        let output = Pipe()
        process.standardOutput = output
        do {
            try process.run()
            let data = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            return CommandResult(code: process.terminationStatus, output: String(decoding: data, as: UTF8.self))
        } catch {
            throw Failure(message: "Could not launch launchctl.")
        }
    }
}
