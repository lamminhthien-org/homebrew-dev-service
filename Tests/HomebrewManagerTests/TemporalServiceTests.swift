import Foundation
import XCTest
@testable import HomebrewManager

final class TemporalServiceTests: XCTestCase {
    func testDevServerArgumentsBindServerAndUIToLoopback() {
        XCTAssertEqual(
            TemporalService.arguments,
            ["server", "start-dev", "--ip", "127.0.0.1", "--port", "7233", "--ui-ip", "127.0.0.1", "--ui-port", "8233"]
        )
        XCTAssertEqual(TemporalService.webUIAddress, "http://127.0.0.1:8233")
    }

    func testControllerStartsAndStopsOnlyAnExecutableInsideTheHomebrewPrefix() throws {
        let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent(".temporal-test-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let bin = root.appendingPathComponent("bin", isDirectory: true)
        try FileManager.default.createDirectory(at: bin, withIntermediateDirectories: true)
        let executable = bin.appendingPathComponent("temporal")
        try Data("#!/bin/sh\nexec /bin/sleep 60\n".utf8).write(to: executable)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: executable.path)

        let controller = TemporalService.Controller()
        XCTAssertTrue(controller.status(prefix: root.path).installed)
        try controller.start(prefix: root.path)
        XCTAssertTrue(controller.status(prefix: root.path).running)
        XCTAssertThrowsError(try controller.start(prefix: root.path))
        controller.stop()
        XCTAssertFalse(controller.status(prefix: root.path).running)
    }

    func testRejectsExecutableSymlinkOutsideTheHomebrewPrefix() throws {
        let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent(".temporal-test-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let bin = root.appendingPathComponent("bin", isDirectory: true)
        try FileManager.default.createDirectory(at: bin, withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(
            atPath: bin.appendingPathComponent("temporal").path,
            withDestinationPath: "/bin/ls"
        )

        XCTAssertThrowsError(try TemporalService.Controller.binary(prefix: root.path))
        XCTAssertFalse(TemporalService.Controller().status(prefix: root.path).installed)
    }
}
