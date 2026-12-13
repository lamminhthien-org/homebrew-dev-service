//! Curated cross-platform service catalog.

use crate::models::{CatalogItem, OsPlatform};

/// Returns the 8 curated `CatalogItem`s tailored for the target operating system.
pub fn catalog_for_os(os: OsPlatform) -> Vec<CatalogItem> {
    let (pg_formula, pg_note) = match os {
        OsPlatform::Macos => (
            "postgresql@17",
            "Versioned formula; other PostgreSQL versions can conflict on port 5432 and require separate data directories. On a default Homebrew install, your macOS username is commonly the database role and database name, usually with no password; the postgres database is also available.",
        ),
        OsPlatform::Linux => (
            "postgresql@17",
            "Versioned formula; other PostgreSQL versions can conflict on port 5432 and require separate data directories. On a default Homebrew install, your Linux username is commonly the database role and database name, usually with no password; the postgres database is also available.",
        ),
        OsPlatform::Windows => (
            "postgresql",
            "Scoop PostgreSQL package; other PostgreSQL installs can conflict on port 5432 and require separate data directories. On a default Scoop install, the postgres superuser role and postgres database are commonly created; check pg_hba.conf for local authentication rules.",
        ),
    };

    let mysql_note = match os {
        OsPlatform::Macos | OsPlatform::Linux => {
            "May conflict with MariaDB on port 3306 and shared data directories. On a default Homebrew install, root is commonly available with no password; authentication can vary if the server was initialized differently."
        }
        OsPlatform::Windows => {
            "May conflict with MariaDB on port 3306 and shared data directories. On a default Scoop install, root is commonly initialized locally; authentication can vary if the server was initialized differently."
        }
    };

    let minio_note = match os {
        OsPlatform::Macos | OsPlatform::Linux => {
            "Default API port 9000 can conflict with other local servers. Homebrew marks this formula deprecated, with a scheduled disable date of 2027-02-17; availability may change."
        }
        OsPlatform::Windows => {
            "Default API port 9000 can conflict with other local servers. Note that Homebrew has deprecated its MinIO formula; check Scoop bucket status and current availability."
        }
    };

    let cerbos_note = match os {
        OsPlatform::Macos | OsPlatform::Linux => {
            "Requires trust confirmation to add the persistent cerbos/tap Homebrew tap and install its package. When started, Cerbos listens on ports 3592 (HTTP) and 3593 (gRPC) and may expose endpoints on all network interfaces."
        }
        OsPlatform::Windows => {
            "Requires explicit trust confirmation before installation and startup. When started, Cerbos listens on ports 3592 (HTTP) and 3593 (gRPC) and may expose endpoints on all network interfaces."
        }
    };

    vec![
        CatalogItem {
            id: "postgresql".to_string(),
            name: "PostgreSQL 17".to_string(),
            description: "Relational database".to_string(),
            formula: pg_formula.to_string(),
            note: Some(pg_note.to_string()),
        },
        CatalogItem {
            id: "mysql".to_string(),
            name: "MySQL".to_string(),
            description: "Relational database".to_string(),
            formula: "mysql".to_string(),
            note: Some(mysql_note.to_string()),
        },
        CatalogItem {
            id: "mariadb".to_string(),
            name: "MariaDB".to_string(),
            description: "Relational database".to_string(),
            formula: "mariadb".to_string(),
            note: Some(
                "May conflict with MySQL on port 3306 and shared data directories.".to_string(),
            ),
        },
        CatalogItem {
            id: "redis".to_string(),
            name: "Redis".to_string(),
            description: "In-memory data store".to_string(),
            formula: "redis".to_string(),
            note: Some("Default port 6379 can conflict with existing servers.".to_string()),
        },
        CatalogItem {
            id: "kafka".to_string(),
            name: "Kafka".to_string(),
            description: "Event streaming platform".to_string(),
            formula: "kafka".to_string(),
            note: Some(
                "Broker configuration and initialization may be required; defaults can conflict with existing brokers."
                    .to_string(),
            ),
        },
        CatalogItem {
            id: "minio".to_string(),
            name: "MinIO".to_string(),
            description: "Object storage server".to_string(),
            formula: "minio".to_string(),
            note: Some(minio_note.to_string()),
        },
        CatalogItem {
            id: "temporal".to_string(),
            name: "Temporal".to_string(),
            description: "Workflow development server and Web UI".to_string(),
            formula: "temporal".to_string(),
            note: Some(
                "Runs an app-session dev server on loopback ports 7233 (server) and 8233 (Web UI) that stops when the app exits; for local development only."
                    .to_string(),
            ),
        },
        CatalogItem {
            id: "cerbos".to_string(),
            name: "Cerbos".to_string(),
            description: "Authorization service".to_string(),
            formula: "cerbos".to_string(),
            note: Some(cerbos_note.to_string()),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::validation::safe_name;

    #[test]
    fn catalog_contains_all_eight_curated_services_on_every_os() {
        let expected_ids = [
            "postgresql",
            "mysql",
            "mariadb",
            "redis",
            "kafka",
            "minio",
            "temporal",
            "cerbos",
        ];

        for os in [OsPlatform::Macos, OsPlatform::Linux, OsPlatform::Windows] {
            let items = catalog_for_os(os);
            let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
            assert_eq!(ids, expected_ids);

            for item in &items {
                assert!(safe_name(&item.formula), "unsafe formula: {}", item.formula);
                assert!(!item.name.is_empty());
                assert!(!item.description.is_empty());
                assert!(item.note.as_deref().is_some_and(|n| !n.is_empty()));
            }
        }
    }

    #[test]
    fn postgresql_formula_differs_between_homebrew_and_scoop() {
        let mac = catalog_for_os(OsPlatform::Macos);
        let linux = catalog_for_os(OsPlatform::Linux);
        let win = catalog_for_os(OsPlatform::Windows);

        assert_eq!(mac[0].formula, "postgresql@17");
        assert_eq!(linux[0].formula, "postgresql@17");
        assert_eq!(win[0].formula, "postgresql");
        assert_eq!(win[0].name, "PostgreSQL 17");
    }

    #[test]
    fn catalog_notes_include_required_ports_and_warnings() {
        let items = catalog_for_os(OsPlatform::Macos);
        let by_id = |id: &str| items.iter().find(|i| i.id == id).unwrap();

        assert!(by_id("postgresql").note.as_ref().unwrap().contains("5432"));
        assert!(by_id("mysql").note.as_ref().unwrap().contains("3306"));
        assert!(by_id("mariadb").note.as_ref().unwrap().contains("3306"));
        assert!(by_id("redis").note.as_ref().unwrap().contains("6379"));
        assert!(by_id("minio").note.as_ref().unwrap().contains("9000"));
        assert!(by_id("minio").note.as_ref().unwrap().contains("deprecated"));
        assert!(by_id("temporal").note.as_ref().unwrap().contains("7233"));
        assert!(by_id("temporal").note.as_ref().unwrap().contains("8233"));
        assert!(by_id("cerbos").note.as_ref().unwrap().contains("3592"));
        assert!(by_id("cerbos").note.as_ref().unwrap().contains("3593"));
    }
}
