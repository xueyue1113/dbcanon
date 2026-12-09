use std::sync::Arc;

use dbcanon_driver::{Driver, DriverFactory, DriverInfo, DriverKind};
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::{ConnectionTarget, DbCanonError};

pub fn factories() -> Vec<Arc<dyn DriverFactory>> {
    #[allow(unused_mut)]
    let mut factories: Vec<Arc<dyn DriverFactory>> = Vec::new();
    #[cfg(feature = "sqlite")]
    factories.push(Arc::new(dbcanon_driver_sqlite::SqliteDriverFactory));
    #[cfg(feature = "doris")]
    factories.push(Arc::new(dbcanon_driver_doris::DorisDriverFactory));
    factories
}

pub fn driver_infos() -> Vec<DriverInfo> {
    factories().iter().map(|factory| factory.info()).collect()
}

pub fn available_kinds() -> Vec<DriverKind> {
    factories().iter().map(|factory| factory.kind()).collect()
}

pub fn has_driver(kind: DriverKind) -> bool {
    available_kinds().contains(&kind)
}

pub fn factory_for(kind: DriverKind) -> Result<Arc<dyn DriverFactory>, DbCanonError> {
    dbcanon_driver::factory_for_kind(&factories(), kind).map(Arc::clone)
}

pub fn factory_for_target(target: &ConnectionTarget) -> Result<Arc<dyn DriverFactory>, DbCanonError> {
    dbcanon_driver::factory_for_target(target, &factories()).map(Arc::clone)
}

pub fn create_driver(target: &ConnectionTarget) -> Result<Arc<dyn Driver>, DbCanonError> {
    dbcanon_driver::create_driver(target, &factories())
}

pub fn create_driver_with_password(
    target: &ConnectionTarget,
    password: Option<&str>,
) -> Result<Arc<dyn Driver>, DbCanonError> {
    dbcanon_driver::create_driver_with_password(target, password, &factories())
}

pub fn dialect(kind: DriverKind) -> SqlDialect {
    SqlDialect::for_driver(kind)
}

pub fn dialect_name(kind: DriverKind) -> &'static str {
    SqlDialect::for_driver_name(kind)
}

#[cfg(test)]
mod tests {
    use dbcanon_types::ConnectionConfig;

    use super::*;

    fn config(
        db_type: DriverKind,
        database: &str,
        host: Option<&str>,
        port: Option<u16>,
    ) -> ConnectionConfig {
        ConnectionConfig {
            name: "target".to_string(),
            db_type,
            database: Some(database.to_string()),
            host: host.map(str::to_string),
            port,
            username: host.map(|_| "reader".to_string()),
        }
    }

    fn target(db_type: DriverKind, port: Option<u16>) -> ConnectionTarget {
        ConnectionTarget {
            config: config(db_type, "sales", Some("fe.internal"), port),
        }
    }

    #[test]
    fn catalog_registers_one_info_per_factory() {
        let kinds = available_kinds();
        let infos = driver_infos();
        assert_eq!(infos.len(), kinds.len());
        for (info, kind) in infos.iter().zip(&kinds) {
            assert_eq!(info.kind, *kind);
            assert_eq!(info.name, kind.as_str());
            assert_eq!(info.default_port, kind.default_port());
            assert!(
                info.description.contains("read-only"),
                "{}",
                info.description
            );
        }
    }

    #[test]
    fn the_empty_mysql_shell_is_never_registered() {
        assert!(!has_driver(DriverKind::Mysql));
        let error = factory_for(DriverKind::Mysql)
            .err()
            .expect("the empty mysql crate must not be registered as a driver");
        assert!(error.to_string().contains("db_type=mysql"), "{error}");
        let error = create_driver(&target(DriverKind::Mysql, Some(3306)))
            .err()
            .expect("a mysql target must not reach any registered driver");
        assert!(error.to_string().contains("db_type=mysql"), "{error}");
    }

    #[cfg(feature = "sqlite")]
    #[test]
    fn sqlite_is_registered_and_reaches_its_own_factory() {
        assert!(has_driver(DriverKind::Sqlite));
        let factory = factory_for(DriverKind::Sqlite).unwrap();
        assert_eq!(factory.kind(), DriverKind::Sqlite);
        assert_eq!(
            factory_for_target(&target(DriverKind::Sqlite, None))
                .unwrap()
                .kind(),
            DriverKind::Sqlite
        );
    }

    #[cfg(feature = "doris")]
    #[test]
    fn doris_is_registered_and_keeps_port_3306() {
        assert!(has_driver(DriverKind::Doris));
        assert_eq!(dialect_name(DriverKind::Doris), "doris");
        assert_eq!(
            factory_for_target(&target(DriverKind::Doris, Some(3306)))
                .unwrap()
                .kind(),
            DriverKind::Doris
        );
        assert_eq!(
            factory_for_target(&target(DriverKind::Doris, None))
                .unwrap()
                .kind(),
            DriverKind::Doris
        );
    }

    #[cfg(all(feature = "sqlite", feature = "doris"))]
    #[test]
    fn dispatch_is_independent_of_registration_order() {
        let all = factories();
        let mut reversed = all.clone();
        reversed.reverse();
        assert_eq!(
            all.iter().map(|factory| factory.kind()).collect::<Vec<_>>(),
            vec![DriverKind::Sqlite, DriverKind::Doris]
        );
        for db_type in [DriverKind::Sqlite, DriverKind::Doris] {
            let target = target(db_type, Some(3306));
            let forward = dbcanon_driver::factory_for_target(&target, &all)
                .unwrap()
                .kind();
            let backward = dbcanon_driver::factory_for_target(&target, &reversed)
                .unwrap()
                .kind();
            assert_eq!(forward, db_type);
            assert_eq!(backward, db_type);
        }
    }

    #[cfg(all(feature = "sqlite", feature = "doris"))]
    #[test]
    fn both_real_drivers_survive_a_round_trip_through_the_catalog() {
        let kinds = available_kinds();
        assert_eq!(kinds, vec![DriverKind::Sqlite, DriverKind::Doris]);
        for kind in kinds {
            assert_eq!(dialect(kind), SqlDialect::for_driver(kind));
            assert_eq!(dialect_name(kind), kind.as_str());
        }
    }
}
