import Foundation

enum TemporalService {
    static let arguments = [
        "server", "start-dev",
        "--ip", "127.0.0.1",
        "--port", "7233",
        "--ui-ip", "127.0.0.1",
        "--ui-port", "8233"
    ]
    static let webUIAddress = "http://127.0.0.1:8233"

    struct Status {
        let installed: Bool
        let running: Bool
    }

    struct Failure: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    final class Controller {
        private var process: Process?
        var onTermination: (() -> Void)?

        deinit {
            guard let process, process.isRunning else { return }
            process.terminate()
            process.waitUntilExit()
        }

        func status(prefix: String?) -> Status {
            Status(installed: prefix.flatMap { try? Self.binary(prefix: $0) } != nil,
                   running: process?.isRunning == true)
        }

        func start(prefix: String) throws {
            guard process?.isRunning != true else {
                throw Failure(message: "The Temporal dev server is already running.")
            }
            let executable = try Self.binary(prefix: prefix)
            let child = Process()
            child.executableURL = URL(fileURLWithPath: executable)
            child.arguments = TemporalService.arguments
            child.standardInput = FileHandle.nullDevice
            child.standardOutput = FileHandle.nullDevice
            child.standardError = FileHandle.nullDevice
            let processID = ObjectIdentifier(child)
            child.terminationHandler = { [weak self] _ in
                Task { @MainActor in
                    guard let self, let process = self.process,
                          ObjectIdentifier(process) == processID else { return }
                    self.process = nil
                    self.onTermination?()
                }
            }
            process = child
            do {
                try child.run()
            } catch {
                process = nil
                throw Failure(message: "Could not launch the Temporal dev server.")
            }
        }

        func stop() {
            guard let process else { return }
            if process.isRunning {
                process.terminate()
                process.waitUntilExit()
            }
            self.process = nil
        }

        static func binary(prefix: String) throws -> String {
            guard prefix.hasPrefix("/"), !prefix.contains("\0") else {
                throw Failure(message: "The Homebrew prefix is invalid.")
            }
            let root = URL(fileURLWithPath: prefix, isDirectory: true)
                .standardizedFileURL.resolvingSymlinksInPath().path
            let candidate = URL(fileURLWithPath: root, isDirectory: true)
                .appendingPathComponent("bin/temporal")
            let resolved = candidate.resolvingSymlinksInPath().standardizedFileURL.path
            var isDirectory: ObjCBool = false
            guard root != "/", resolved.hasPrefix(root + "/"),
                  FileManager.default.fileExists(atPath: resolved, isDirectory: &isDirectory),
                  !isDirectory.boolValue, FileManager.default.isExecutableFile(atPath: resolved) else {
                throw Failure(message: "An executable Temporal CLI was not found inside the Homebrew prefix.")
            }
            return resolved
        }
    }
}
