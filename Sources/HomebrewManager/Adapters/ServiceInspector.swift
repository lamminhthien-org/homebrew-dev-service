import Foundation

enum ServiceInspector {
    static func inspect(name: String, prefix: String) -> [String] {
        let formula = name.split(separator: "/").last.map(String.init)?.lowercased() ?? ""
        let components = formula.split(separator: "@", omittingEmptySubsequences: false)
        let base = String(components.first ?? "")
        let hasValidVersion = components.count == 1 || (
            components.count == 2 &&
            !components[1].isEmpty &&
            components[1].allSatisfy { $0.isASCII && ($0.isNumber || $0 == ".") }
        )

        guard hasValidVersion else {
            return ["Service details are unknown for this formula."]
        }

        let configurationPaths: [String]
        var details: [String]

        switch base {
        case "postgresql", "postgres":
            if components.count == 2 && base == "postgresql" {
                configurationPaths = ["var/\(formula)/postgresql.conf"]
            } else {
                configurationPaths = ["var/postgres/postgresql.conf", "var/postgresql/postgresql.conf"]
            }
            details = [
                "Common default port: 5432 (not verified; the running port is unknown).",
                "Credentials: PostgreSQL roles and authentication are installation-specific. Try `psql -d postgres -c '\\du'` to list roles if you can connect; passwords cannot be recovered from password hashes.",
                "Documentation: https://www.postgresql.org/docs/current/runtime-config-connection.html"
            ]
        case "mysql", "mariadb":
            configurationPaths = ["etc/my.cnf", "etc/mysql/my.cnf", "etc/my.cnf.d/server.cnf"]
            details = [
                "Common default port: 3306 (not verified; the running port is unknown).",
                "MySQL and MariaDB can conflict if they use the same port or socket.",
                "Credentials: accounts and authentication are installation-specific. An authorized administrator can list accounts with `mysql -u root -p -e 'SELECT User, Host FROM mysql.user;'`; stored password hashes cannot be recovered as passwords.",
                base == "mysql"
                    ? "Documentation: https://dev.mysql.com/doc/refman/en/option-files.html"
                    : "Documentation: https://mariadb.com/kb/en/configuring-mariadb-with-option-files/"
            ]
        case "redis":
            configurationPaths = ["etc/redis.conf"]
            details = [
                "Common default port: 6379 (not verified; the running port is unknown).",
                "Credentials: Redis authentication may be disabled or configured with a password or ACLs. If authorized, `redis-cli ACL USERS` lists ACL usernames; check the active configuration or secret manager for credentials.",
                "Documentation: https://redis.io/docs/latest/operate/oss_and_stack/management/config/"
            ]
        case "kafka":
            configurationPaths = ["etc/kafka/server.properties", "etc/kafka/kraft/server.properties"]
            details = [
                "Common default broker port: 9092 (not verified; configured listeners are unknown).",
                "Documentation: https://kafka.apache.org/documentation/#brokerconfigs"
            ]
        case "minio":
            configurationPaths = []
            details = [
                "Common default API port: 9000 (not verified; the running port is unknown).",
                "Configuration location: unknown; deployment arguments and environment may override settings.",
                "Homebrew's minio formula is deprecated; check its current availability and supported alternatives.",
                "Formula status: https://formulae.brew.sh/formula/minio"
            ]
        case "cerbos":
            configurationPaths = []
            details = [
                "Common default ports: 3592 (HTTP) and 3593 (gRPC), not verified; running ports are unknown.",
                "Configuration location: unknown; it depends on how Cerbos is launched.",
                "Documentation: https://docs.cerbos.dev/cerbos/latest/configuration/"
            ]
        default:
            return ["Service details are unknown for this formula."]
        }

        if !configurationPaths.isEmpty {
            guard !prefix.isEmpty, prefix.hasPrefix("/") else {
                details.append("Configuration candidates unavailable: Homebrew prefix is unknown.")
                return details
            }

            let root = URL(fileURLWithPath: prefix, isDirectory: true)
            for relativePath in configurationPaths {
                let path = root.appendingPathComponent(relativePath).path
                var isDirectory: ObjCBool = false
                if FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory),
                   !isDirectory.boolValue {
                    details.append("Configuration candidate found: \(path)")
                } else {
                    details.append("Configuration candidate not found or inaccessible: \(path)")
                }
            }
            details.append("Candidates may not be active; includes, arguments, environment, or other files can override settings. File contents were not read.")
        }

        return details
    }
}
