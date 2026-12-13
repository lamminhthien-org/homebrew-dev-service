import XCTest
@testable import HomebrewManager

final class BrewBackendTests: XCTestCase {
    func testInfoReportsRunningAndRegistrationSeparately() throws {
        let list = try XCTUnwrap(BrewBackend.jsonRows("""
        [{"name":"redis","status":"started","user":"alice","file":"/example.plist","exit_code":null}]
        """)?.first)
        let info = try XCTUnwrap(BrewBackend.jsonRows("""
        [{"name":"redis","status":"started","running":true,"registered":false,"pid":123,"user":"alice"}]
        """)?.first)

        let service = try XCTUnwrap(BrewBackend.service(name: "redis", row: list, extra: info))
        XCTAssertEqual(service.running, true)
        XCTAssertEqual(service.registered, false)
        XCTAssertEqual(service.pid, 123)
        XCTAssertEqual(service.user, "alice")
        XCTAssertTrue(service.status.contains("readiness not checked"))
    }

    func testMissingFieldsRemainUnknownRatherThanInferringStarted() throws {
        let row = try XCTUnwrap(BrewBackend.jsonRows("""
        [{"name":"redis","status":"started","user":null,"exit_code":null}]
        """)?.first)
        let service = try XCTUnwrap(BrewBackend.service(name: "redis", row: row, extra: [:]))

        XCTAssertTrue(service.status.contains("running unknown"))
        XCTAssertTrue(service.status.contains("registration unknown"))
        XCTAssertNil(service.running)
        XCTAssertNil(service.registered)
        XCTAssertNil(service.pid)
        XCTAssertNil(service.user)
    }

    func testErrorStatusDoesNotImplyRunningOrUnregistered() throws {
        let info = try XCTUnwrap(BrewBackend.jsonRows("""
        [{"name":"redis","status":"error 256","running":false,"registered":true,"pid":null}]
        """)?.first)
        let service = try XCTUnwrap(BrewBackend.service(name: "redis", row: [:], extra: info))

        XCTAssertEqual(service.status, "error 256")
        XCTAssertEqual(service.running, false)
        XCTAssertEqual(service.registered, true)
        XCTAssertNil(service.pid)
    }

    func testRootOwnedServicesAreExcluded() throws {
        let rootList = try XCTUnwrap(BrewBackend.jsonRows("""
        [{"name":"redis","status":"started","user":"root"}]
        """)?.first)
        let rootInfo = try XCTUnwrap(BrewBackend.jsonRows("""
        [{"name":"redis","running":true,"registered":true,"user":"root"}]
        """)?.first)

        XCTAssertNil(BrewBackend.service(name: "redis", row: rootList, extra: [:]))
        XCTAssertNil(BrewBackend.service(name: "redis", row: [:], extra: rootInfo))
    }

    func testSearchParsingDeduplicatesAndRejectsUnsafeNames() {
        let results = BrewBackend.searchResults("""
        redis
        redis@6.2 redis ✔
        homebrew/core/postgresql@17
        --help ../unsafe bad;command
        """)

        XCTAssertEqual(results.map(\.formula), ["redis", "redis@6.2", "homebrew/core/postgresql@17"])
        XCTAssertTrue(results.allSatisfy { $0.note?.contains("may not provide") == true })
    }

    func testMalformedServiceJSONIsRejected() {
        XCTAssertNil(BrewBackend.jsonRows("not json"))
        XCTAssertNil(BrewBackend.jsonRows(#""not an object""#))
    }

    func testUninstallUsesFormulaCommandRatherThanServicesSubcommand() {
        XCTAssertEqual(
            BrewBackend.arguments(for: .uninstall, serviceName: "homebrew/core/postgresql@17"),
            ["uninstall", "--formula", "homebrew/core/postgresql@17"]
        )
    }

    func testLoginStartCommandsUseHomebrewServicesSemantics() {
        XCTAssertEqual(
            BrewBackend.loginArguments(enabled: true, running: false, serviceName: "redis"),
            [["services", "restart", "redis"]]
        )
        XCTAssertEqual(
            BrewBackend.loginArguments(enabled: false, running: true, serviceName: "redis"),
            [["services", "stop", "redis"], ["services", "run", "redis"]]
        )
        XCTAssertEqual(
            BrewBackend.loginArguments(enabled: false, running: false, serviceName: "redis"),
            [["services", "stop", "redis"]]
        )
        XCTAssertNil(BrewBackend.loginArguments(enabled: false, running: nil, serviceName: "redis"))
    }
}
