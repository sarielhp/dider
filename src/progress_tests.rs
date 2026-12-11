use super::*;

#[test]
fn test_format_elapsed_seconds() {
    let d = Duration::from_millis(1500);
    assert_eq!(format_elapsed(d), "(1.5s)");

    let d_zero = Duration::from_millis(0);
    assert_eq!(format_elapsed(d_zero), "(0.0s)");

    let d_sub = Duration::from_millis(450);
    assert_eq!(format_elapsed(d_sub), "(0.5s)");

    let d_ten = Duration::from_secs(10);
    assert_eq!(format_elapsed(d_ten), "(10.0s)");
}

#[test]
fn test_format_elapsed_minutes() {
    let d = Duration::from_secs(65);
    assert_eq!(format_elapsed(d), "(1m 5s)");

    let d_exact = Duration::from_secs(120);
    assert_eq!(format_elapsed(d_exact), "(2m 0s)");

    let d_hour = Duration::from_secs(3665);
    assert_eq!(format_elapsed(d_hour), "(61m 5s)");
}

#[test]
fn test_spinner_lifecycle_in_tests() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut spinner = Spinner::new("Testing spinner");
    spinner.set_message("Updating message");
    let handle = spinner.handle();
    handle.set_message("Updated via handle");
    assert!(spinner.elapsed() >= Duration::ZERO);
    spinner.success("Lifecycle completed");
}

#[test]
fn test_spinner_warn_and_error() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut spinner = Spinner::new("Warn test");
    spinner.warn("Warning occurred");

    let mut err_spinner = Spinner::new("Error test");
    err_spinner.error("Error occurred");
}

#[test]
fn test_spinner_drop_safety() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    {
        let _spinner = Spinner::new("Drop test");
        // implicitly dropped
    }
}

#[test]
fn test_spinner_println() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let spinner = Spinner::new("Print test");
    spinner.println("Informational line");
}
