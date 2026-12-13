import Darwin
import Foundation

enum ServiceLogReader {
    static let byteLimit = 128 * 1024

    struct Entry {
        let label: String
        let path: String
        let text: String
        let truncated: Bool
    }

    static func read(logPath: String?, errorLogPath: String?) -> [Entry] {
        var paths: [(String, String)] = []
        if let logPath, !logPath.isEmpty {
            paths.append(("Output", logPath))
        }
        if let errorLogPath, !errorLogPath.isEmpty {
            if paths.first?.1 == errorLogPath {
                paths[0].0 = "Output and error"
            } else {
                paths.append(("Error", errorLogPath))
            }
        }
        return paths.map { read(label: $0.0, path: $0.1) }
    }

    private static func read(label: String, path: String) -> Entry {
        func unavailable(_ message: String) -> Entry {
            Entry(label: label, path: path, text: message, truncated: false)
        }
        guard path.hasPrefix("/"), !path.contains("\0") else {
            return unavailable("Invalid log path reported by Homebrew.")
        }
        let fd = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC)
        guard fd >= 0 else {
            return unavailable("Log file is missing or cannot be read.")
        }
        let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        defer { try? handle.close() }
        var info = stat()
        guard fstat(fd, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG else {
            return unavailable("The log path is not a regular file.")
        }
        do {
            let size = try handle.seekToEnd()
            let truncated = size > UInt64(byteLimit)
            try handle.seek(toOffset: truncated ? size - UInt64(byteLimit) : 0)
            let data = try handle.read(upToCount: byteLimit) ?? Data()
            let text = data.isEmpty ? "The log file is empty." : String(decoding: data, as: UTF8.self)
            return Entry(label: label, path: path, text: text, truncated: truncated)
        } catch {
            return unavailable("The log file could not be read.")
        }
    }
}
