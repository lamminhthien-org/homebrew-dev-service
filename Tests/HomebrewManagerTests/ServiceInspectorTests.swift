import Foundation
import XCTest
@testable import HomebrewManager

final class ServiceInspectorTests: XCTestCase {
    func testReportsExistingConfigWithoutExposingContents() throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let etc = root.appendingPathComponent("etc", isDirectory: true)
        try FileManager.default.createDirectory(at: etc, withIntermediateDirectories: true)
        try "requirepass test-secret\nport 6380\n".write(
            to: etc.appendingPathComponent("redis.conf"),
            atomically: true,
            encoding: .utf8
        )

        let details = ServiceInspector.inspect(name: "redis", prefix: root.path)
        XCTAssertTrue(details.contains { $0.contains("Configuration candidate found:") })
        XCTAssertTrue(details.contains { $0.contains("6379") && $0.contains("not verified") })
        XCTAssertFalse(details.joined().contains("test-secret"))
        XCTAssertFalse(details.joined().contains("6380"))
    }

    func testVersionedPostgresUsesVersionedDataDirectory() {
        let details = ServiceInspector.inspect(name: "postgresql@17", prefix: "/opt/homebrew")
        XCTAssertTrue(details.contains { $0.contains("/var/postgresql@17/postgresql.conf") })
    }

    func testDatabaseDetailsProvideCredentialGuidance() {
        let postgres = ServiceInspector.inspect(name: "postgresql@17", prefix: "/opt/homebrew")
        let mysql = ServiceInspector.inspect(name: "mysql", prefix: "/opt/homebrew")
        let mariadb = ServiceInspector.inspect(name: "mariadb", prefix: "/opt/homebrew")
        let redis = ServiceInspector.inspect(name: "redis", prefix: "/opt/homebrew")

        XCTAssertTrue(postgres.contains { $0.contains("psql -d postgres") && $0.contains("installation-specific") })
        XCTAssertTrue(mysql.contains { $0.contains("mysql -u root -p") })
        XCTAssertTrue(mariadb.contains { $0.contains("mysql -u root -p") })
        XCTAssertTrue(redis.contains { $0.contains("redis-cli ACL USERS") && $0.contains("authentication may be disabled") })
    }

    func testInvalidFormulaDoesNotProduceConfigurationPaths() {
        let details = ServiceInspector.inspect(name: "postgresql@../../etc", prefix: "/opt/homebrew")
        XCTAssertEqual(details, ["Service details are unknown for this formula."])
    }
}
