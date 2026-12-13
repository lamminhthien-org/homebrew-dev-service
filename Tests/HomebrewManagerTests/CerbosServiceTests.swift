import Darwin
import Foundation
import XCTest
@testable import HomebrewManager

final class CerbosServiceTests: XCTestCase {
    func testStartRequiresConsentAndRejectsRunOnly() throws {
        try withFixture { root, adapter, calls in
            XCTAssertThrowsError(try adapter.start(prefix: root.path, policyDirectory: root.path, atLogin: true, confirmed: false))
            XCTAssertThrowsError(try adapter.start(prefix: root.path, policyDirectory: root.path, atLogin: false, confirmed: true))
            XCTAssertTrue(calls.commands.isEmpty)
        }
    }

    func testLoginStartAndOwnedStopUseExactLaunchdTarget() throws {
        try withFixture { root, adapter, calls in
            let policy = root.appendingPathComponent("policies with spaces")
            try FileManager.default.createDirectory(at: policy, withIntermediateDirectories: false)
            try adapter.start(prefix: root.path, policyDirectory: policy.path, atLogin: true, confirmed: true)
            let plist = root.appendingPathComponent("Library/LaunchAgents/\(CerbosService.label).plist")
            let data = try Data(contentsOf: plist)
            let contents = try XCTUnwrap(try PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any])
            let arguments = try XCTUnwrap(contents["ProgramArguments"] as? [String])
            XCTAssertEqual(arguments, [root.appendingPathComponent("bin/cerbos").path, "server", "--set=storage.disk.directory=\(policy.path)"])
            XCTAssertEqual(contents["RunAtLoad"] as? Bool, true)
            XCTAssertEqual(calls.commands[0], ["bootstrap", "gui/\(getuid())", plist.path])
            XCTAssertEqual(adapter.status(prefix: root.path).registered, true)
            try adapter.stop()
            XCTAssertEqual(calls.commands.last, ["bootout", "gui/\(getuid())/\(CerbosService.label)"])
            XCTAssertFalse(FileManager.default.fileExists(atPath: plist.path))
        }
    }

    func testForeignPlistIsNeverOverwrittenOrStopped() throws {
        try withFixture { root, adapter, calls in
            let directory = root.appendingPathComponent("Library/LaunchAgents")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            let plist = directory.appendingPathComponent("\(CerbosService.label).plist")
            let foreign = Data("foreign".utf8)
            try foreign.write(to: plist)
            XCTAssertThrowsError(try adapter.start(prefix: root.path, policyDirectory: root.path, atLogin: true, confirmed: true))
            XCTAssertThrowsError(try adapter.stop())
            XCTAssertEqual(try Data(contentsOf: plist), foreign)
            XCTAssertTrue(calls.commands.isEmpty)
        }
    }

    func testForeignLoadedJobIsNotStopped() throws {
        try withFixture { root, adapter, calls in
            try adapter.start(prefix: root.path, policyDirectory: root.path, atLogin: true, confirmed: true)
            calls.printPath = "/somewhere/foreign.plist"
            XCTAssertThrowsError(try adapter.stop())
            XCTAssertFalse(calls.commands.contains { $0.first == "bootout" })
            XCTAssertNil(adapter.status(prefix: root.path).registered)
        }
    }

    func testRejectsBinarySymlinkOutsidePrefix() throws {
        try withFixture { root, adapter, calls in
            let binary = root.appendingPathComponent("bin/cerbos")
            try FileManager.default.removeItem(at: binary)
            try FileManager.default.createSymbolicLink(atPath: binary.path, withDestinationPath: "/bin/ls")
            XCTAssertFalse(adapter.status(prefix: root.path).installed)
            XCTAssertThrowsError(try adapter.start(prefix: root.path, policyDirectory: root.path, atLogin: true, confirmed: true))
            XCTAssertTrue(calls.commands.isEmpty)
        }
    }

    func testFailedBootstrapRemovesOnlyNewFiles() throws {
        try withFixture { root, adapter, calls in
            calls.bootstrapCode = 5
            XCTAssertThrowsError(try adapter.start(prefix: root.path, policyDirectory: root.path, atLogin: true, confirmed: true))
            let plist = root.appendingPathComponent("Library/LaunchAgents/\(CerbosService.label).plist")
            let receipt = root.appendingPathComponent("Library/Application Support/HomebrewServiceManager/cerbos-launch-agent.receipt")
            XCTAssertFalse(FileManager.default.fileExists(atPath: plist.path))
            XCTAssertFalse(FileManager.default.fileExists(atPath: receipt.path))
            XCTAssertFalse(calls.commands.contains { $0.first == "bootout" })
        }
    }

    private final class Calls {
        var commands: [[String]] = []
        var printPath = ""
        var bootstrapCode: Int32 = 0
    }

    private func withFixture(_ body: (URL, CerbosService.Adapter, Calls) throws -> Void) throws {
        let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent(".cerbos-test-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(at: root.appendingPathComponent("bin"), withIntermediateDirectories: true)
        let binary = root.appendingPathComponent("bin/cerbos")
        try Data("#!/bin/sh\n".utf8).write(to: binary)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: binary.path)
        let calls = Calls()
        calls.printPath = root.appendingPathComponent("Library/LaunchAgents/\(CerbosService.label).plist").path
        let adapter = CerbosService.Adapter(home: root, uid: getuid()) { args in
            calls.commands.append(args)
            return CerbosService.CommandResult(code: args.first == "bootstrap" ? calls.bootstrapCode : 0,
                                                output: "path = \(calls.printPath)\n")
        }
        try body(root, adapter, calls)
    }
}
