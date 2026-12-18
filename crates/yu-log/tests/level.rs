use yu_log::console::MinLevel;
use yu_log::facade::FacadeLevel;
use yu_log::level::LogLevel;

#[test]
fn parses_every_documented_value() {
    for level in LogLevel::ALL {
        assert_eq!(LogLevel::parse(level.as_str()), Ok(level));
    }
    assert_eq!(LogLevel::parse("  VERBOSE "), Ok(LogLevel::Verbose));
    assert_eq!(
        LogLevel::parse(""),
        Ok(LogLevel::Info),
        "empty string = default"
    );
}

#[test]
fn rejects_unknown_and_lists_choices_once() {
    let error = LogLevel::parse("loud").unwrap_err();
    assert!(
        error.contains("verbose"),
        "the error text must list all accepted values: {error}"
    );
    assert_eq!(
        LogLevel::from_value_or_default(Some("loud")),
        LogLevel::Info
    );
}

#[test]
fn verbose_is_the_lowest_facade_level_not_a_downgrade() {
    assert_eq!(LogLevel::Verbose.facade_level(), FacadeLevel::Trace);
    assert_eq!(LogLevel::Trace.facade_level(), FacadeLevel::Trace);
    assert_eq!(LogLevel::Info.facade_level(), FacadeLevel::Info);
    assert_eq!(LogLevel::Quiet.facade_level(), FacadeLevel::Warn);
}

#[test]
fn kernel_threshold_matches_legacy_mapping() {
    assert_eq!(LogLevel::Quiet.min_level(), MinLevel::Quiet);
    assert_eq!(LogLevel::Warn.min_level(), MinLevel::Quiet);
    assert_eq!(LogLevel::Info.min_level(), MinLevel::Normal);
    assert_eq!(LogLevel::Trace.min_level(), MinLevel::Normal);
    assert_eq!(LogLevel::Verbose.min_level(), MinLevel::Verbose);
}
