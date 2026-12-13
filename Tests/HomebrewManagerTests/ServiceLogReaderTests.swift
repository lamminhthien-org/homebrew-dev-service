import Foundation
import XCTest
@testable import HomebrewManager

final class ServiceLogReaderTests: XCTestCase {
    func testReadsDistinctLogsAndDeduplicatesSharedPath() throws {
        try withDirectory { directory in
            let output = directory.appendingPathComponent("output.log")
            let error = directory.appendingPathComponent("error.log")
            try "hello".write(to: output, atomically: true, encoding: .utf8)
            try "failure".write(to: error, atomically: true, encoding: .utf8)

            let entries = ServiceLogReader.read(logPath: output.path, errorLogPath: error.path)
            XCTAssertEqual(entries.map(\.text), ["hello", "failure"])
            XCTAssertEqual(entries.map(\.label), ["Output", "Error"])
            let shared = ServiceLogReader.read(logPath: output.path, errorLogPath: output.path)
            XCTAssertEqual(shared.count, 1)
            XCTAssertEqual(shared[0].label, "Output and error")

            try "new output".write(to: output, atomically: true, encoding: .utf8)
            XCTAssertEqual(ServiceLogReader.read(logPath: output.path, errorLogPath: nil)[0].text, "new output")
        }
    }

    func testBoundsLargeLogAndHandlesUnavailablePaths() throws {
        try withDirectory { directory in
            let file = directory.appendingPathComponent("large.log")
            try (String(repeating: "a", count: ServiceLogReader.byteLimit) + "end")
                .write(to: file, atomically: true, encoding: .utf8)
            let entry = try XCTUnwrap(ServiceLogReader.read(logPath: file.path, errorLogPath: nil).first)
            XCTAssertTrue(entry.truncated)
            XCTAssertEqual(entry.text.utf8.count, ServiceLogReader.byteLimit)
            XCTAssertTrue(entry.text.hasSuffix("end"))
            XCTAssertTrue(ServiceLogReader.read(logPath: nil, errorLogPath: nil).isEmpty)
            XCTAssertTrue(ServiceLogReader.read(logPath: "relative", errorLogPath: nil)[0].text.contains("Invalid"))
            XCTAssertTrue(ServiceLogReader.read(logPath: directory.appendingPathComponent("missing").path, errorLogPath: nil)[0].text.contains("missing"))
            XCTAssertTrue(ServiceLogReader.read(logPath: directory.path, errorLogPath: nil)[0].text.contains("not a regular file"))
        }
    }

    func testServiceParsesHomebrewLogMetadata() throws {
        let service = try XCTUnwrap(BrewBackend.service(name: "redis", row: [:], extra: [
            "log_path": "/logs/out", "error_log_path": "/logs/err"
        ]))
        XCTAssertEqual(service.logPath, "/logs/out")
        XCTAssertEqual(service.errorLogPath, "/logs/err")
    }

    private func withDirectory(_ body: (URL) throws -> Void) throws {
        let directory = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent(".build/log-reader-tests-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        try body(directory)
    }
}
