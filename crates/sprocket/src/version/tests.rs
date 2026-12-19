use std::cmp::Ordering;

use super::*;

#[test]
fn orders_common_maven_versions() {
    let ordered = [
        "1.0-alpha",
        "1.0-beta",
        "1.0-rc1",
        "1.0-SNAPSHOT",
        "1.0",
        "1.0-sp1",
        "1.0.1",
        "1.1",
        "2.0",
        "33.4.0-android",
        "33.4.0-jre",
    ];
    for window in ordered.windows(2) {
        assert_eq!(
            compare_versions(window[0], window[1]),
            Ordering::Less,
            "{} should be less than {}",
            window[0],
            window[1]
        );
    }
    assert_eq!(compare_versions("1.0", "1.0.0"), Ordering::Equal);
    assert_eq!(compare_versions("1.0-ga", "1.0"), Ordering::Equal);
    assert_eq!(compare_versions("1.0.Final", "1.0"), Ordering::Equal);
    assert_eq!(compare_versions("2.0.0.RELEASE", "2.0"), Ordering::Equal);
}

#[test]
fn matches_ranges_and_prefixes() {
    assert!(version_matches("[1.0,2.0)", "1.5"));
    assert!(!version_matches("[1.0,2.0)", "2.0"));
    assert!(version_matches("(,1.0],[1.2,)", "1.0"));
    assert!(version_matches("(,1.0],[1.2,)", "1.5"));
    assert!(!version_matches("(,1.0],[1.2,)", "1.1"));
    assert!(version_matches("1.+", "1.9"));
    assert!(!version_matches("1.+", "2.0"));
    assert!(version_matches("latest.release", "3.2.1"));
    assert!(!version_matches("latest.release", "3.2.1-SNAPSHOT"));
}

#[test]
fn selects_highest_matching_version() {
    let versions = vec![
        "1.0".to_owned(),
        "1.5".to_owned(),
        "2.0".to_owned(),
        "2.1-SNAPSHOT".to_owned(),
    ];
    assert_eq!(select_version("1.+", &versions).as_deref(), Some("1.5"));
    assert_eq!(select_version("*", &versions).as_deref(), Some("2.0"));
    assert_eq!(
        select_version("latest.integration", &versions).as_deref(),
        Some("2.1-SNAPSHOT")
    );
}
