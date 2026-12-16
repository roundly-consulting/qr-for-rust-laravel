//! The crate follows the package rules.

const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn runtime_dependencies_follow_the_policy() {
    testing_for_rust_laravel::deps::assert_runtime_deps_allowed(DIR, &["rsa", "p384", "p521"]);
}

#[test]
fn the_manifest_keeps_the_package_rules() {
    testing_for_rust_laravel::manifest::assert_manifest_conforms(DIR);
}

#[test]
fn every_language_has_the_same_lines() {
    testing_for_rust_laravel::lang::assert_locales_match(DIR, &["en", "sk"]);
}

#[test]
fn the_manager_reaches_every_action() {
    testing_for_rust_laravel::api::assert_manager_reaches_every_action(DIR, 0);
}

#[test]
fn no_rust_type_path_reaches_markup_or_errors() {
    use qr_for_rust_laravel::payloads::{LockedOption, Text};
    use qr_for_rust_laravel::{Payload, PayloadRequirements, QrError, Sensitivity, qr};

    struct Ticket;

    impl Payload for Ticket {
        fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
            Ok(b"TICKET-1".to_vec())
        }

        fn requirements(&self) -> PayloadRequirements {
            PayloadRequirements {
                locked: vec![LockedOption::Sensitivity],
                ..PayloadRequirements::default()
            }
        }

        fn sensitivity(&self) -> Sensitivity {
            Sensitivity::Personal
        }

        fn description(&self) -> Option<String> {
            None
        }
    }

    assert_eq!(Ticket.type_name(), "Ticket");
    assert_eq!(Text::new("x").type_name(), "Text");
    let markup = qr().make(Ticket).render().unwrap().to_markup();
    assert!(!markup.contains("::"));
    let error = qr().make(Ticket).sensitivity(Sensitivity::Public).render().unwrap_err();
    assert_eq!(
        error.to_string(),
        "The [sensitivity] option is fixed by the Ticket payload specification and cannot be overridden."
    );
}
