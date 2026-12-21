//! The runtime zone is the family's zone type from `caiz`, not a local copy,
//! and the package names the forge it is served from.

#[test]
fn a_declared_runtime_carries_the_caiz_zone() {
    for zone in caiz::ALL {
        let text = format!(
            "[[runtime]]\nid = \"r\"\ntitle = \"R\"\nbackend = \"b\"\nzone = \"{zone}\"\nendpoint = \"/run/r.sock\"\n"
        );
        let catalog: cair::RuntimeCatalog = toml::from_str(&text).expect("valid runtime");
        let loaded: caiz::Zone = catalog.runtimes[0].zone;
        assert_eq!(loaded, zone);
    }
}

#[test]
fn repository_url_is_the_forge() {
    assert_eq!(
        env!("CARGO_PKG_REPOSITORY"),
        "https://git.corbet.ch/corbet-ai/cair.git"
    );
}

#[test]
fn a_zone_written_as_a_table_is_refused() {
    let text = "[[runtime]]\nid = \"r\"\ntitle = \"R\"\nbackend = \"b\"\nzone = { public = {} }\nendpoint = \"/run/r.sock\"\n";
    assert!(toml::from_str::<cair::RuntimeCatalog>(text).is_err());
}
