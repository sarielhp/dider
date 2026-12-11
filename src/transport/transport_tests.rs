use super::*;

#[test]
fn test_request_policy_defaults_and_helpers() {
    // `default()` reads the nocfg flag and the loaded config.
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let def = RequestPolicy::default();
    assert!(!def.offline);
    assert!(def.allow_ai);
    assert!(def.allow_web_search);
    assert!(!def.cache_only);
    assert!(def.can_request_online());
    assert!(def.can_request_ai());
    assert!(def.can_request_web());

    let off = RequestPolicy::offline();
    assert!(off.offline);
    assert!(!off.can_request_online());
    assert!(!off.can_request_ai());
    assert!(!off.can_request_web());

    let no_ai = def.with_allow_ai(false);
    assert!(no_ai.can_request_online());
    assert!(!no_ai.can_request_ai());
    assert!(no_ai.can_request_web());

    let cache = RequestPolicy::cache_only();
    assert!(cache.cache_only);
    assert!(!cache.can_request_online());
}

#[test]
fn test_circuit_breaker_threshold_and_cooldown() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut cb = CircuitBreaker::new(Upstream::Dblp);
    assert_eq!(cb.state, CircuitState::Closed);
    assert_eq!(cb.failure_threshold, 3);

    let t0 = 1000u64;
    assert!(!cb.is_open(t0));

    // 1st failure
    cb.record_failure(t0);
    assert_eq!(cb.state, CircuitState::Closed);
    assert!(!cb.is_open(t0));

    // 2nd failure
    cb.record_failure(t0);
    assert_eq!(cb.state, CircuitState::Closed);
    assert!(!cb.is_open(t0));

    // 3rd failure trips circuit
    cb.record_failure(t0);
    assert_eq!(cb.state, CircuitState::Open);
    assert!(cb.is_open(t0));
    assert!(cb.is_open(t0 + 29));

    // After 30s cooldown elapses, transitions to HalfOpen
    assert!(!cb.is_open(t0 + 30));
    assert_eq!(cb.state, CircuitState::HalfOpen);

    // HalfOpen trial probe failure re-trips circuit
    cb.record_failure(t0 + 30);
    assert_eq!(cb.state, CircuitState::Open);
    assert!(cb.is_open(t0 + 30));

    // HalfOpen trial probe success closes circuit
    assert!(!cb.is_open(t0 + 60));
    assert_eq!(cb.state, CircuitState::HalfOpen);
    cb.record_success();
    assert_eq!(cb.state, CircuitState::Closed);
    assert!(!cb.is_open(t0 + 60));
}

#[test]
fn test_gemini_upstream_trips_after_2_failures() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let registry = CircuitBreakerRegistry::new();
    let t0 = 2000u64;

    assert!(!registry.is_open_at(Upstream::Gemini, t0));

    // 1 failure: still closed
    registry.record_failure_at(Upstream::Gemini, t0);
    assert!(!registry.is_open_at(Upstream::Gemini, t0));

    // 2 failures: trips to Open
    registry.record_failure_at(Upstream::Gemini, t0);
    assert!(registry.is_open_at(Upstream::Gemini, t0));
    assert_eq!(registry.state_at(Upstream::Gemini, t0), CircuitState::Open);

    // Reset restores closed
    registry.reset(Upstream::Gemini);
    assert!(!registry.is_open_at(Upstream::Gemini, t0));
    assert_eq!(
        registry.state_at(Upstream::Gemini, t0),
        CircuitState::Closed
    );
}

#[test]
fn test_request_policy_cache_methods() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let policy = RequestPolicy::new().with_no_cache(false);
    assert!(policy.should_read_cache());
    assert!(policy.should_write_cache());

    let no_cache = policy.with_no_cache(true);
    assert!(!no_cache.should_read_cache());
    assert!(!no_cache.should_write_cache());

    let refresh = policy.with_refresh_cache(true);
    assert!(!refresh.should_read_cache());
    assert!(refresh.should_write_cache());
}

#[test]
fn test_request_policy_default_follows_config() {
    // Both reads must observe the same config snapshot.
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let policy = RequestPolicy::default();
    let config = crate::config::Config::load();
    assert_eq!(policy.no_cache, !config.enable_cache);
}

#[test]
fn test_upstream_from_service() {
    assert_eq!(Upstream::from_service("crossref"), Some(Upstream::Crossref));
    assert_eq!(Upstream::from_service("CROSSREF"), Some(Upstream::Crossref));
    assert_eq!(Upstream::from_service("dblp"), Some(Upstream::Dblp));
    assert_eq!(Upstream::from_service("arxiv"), Some(Upstream::Arxiv));
    assert_eq!(Upstream::from_service("gemini"), Some(Upstream::Gemini));
    assert_eq!(Upstream::from_service("openalex"), Some(Upstream::OpenAlex));
    assert_eq!(Upstream::from_service("OPENALEX"), Some(Upstream::OpenAlex));
    assert_eq!(
        Upstream::from_service("semanticscholar"),
        Some(Upstream::SemanticScholar)
    );
    assert_eq!(
        Upstream::from_service("semantic_scholar"),
        Some(Upstream::SemanticScholar)
    );
    assert_eq!(
        Upstream::from_service("s2"),
        Some(Upstream::SemanticScholar)
    );
    assert_eq!(Upstream::from_service("doi"), Some(Upstream::Doi));
    assert_eq!(Upstream::Doi.as_str(), "doi");
    assert_eq!(Upstream::from_service("unknown"), None);
}

#[test]
fn test_semanticscholar_upstream_threshold_and_cooldown() {
    assert_eq!(Upstream::SemanticScholar.as_str(), "semanticscholar");
    assert_eq!(Upstream::SemanticScholar.failure_threshold(), 2);
    assert_eq!(
        Upstream::SemanticScholar.cooldown(),
        Duration::from_secs(60)
    );
    assert!(!Upstream::SemanticScholar.should_trip_immediately_on_429());
    assert!(Upstream::OpenAlex.should_trip_immediately_on_429());
}

#[test]
fn test_circuit_breaker_registry_trip() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let registry = CircuitBreakerRegistry::new();
    let t0 = 5000u64;
    assert!(!registry.is_open_at(Upstream::OpenAlex, t0));

    registry.trip_at(Upstream::OpenAlex, t0);
    assert!(registry.is_open_at(Upstream::OpenAlex, t0));
    assert_eq!(
        registry.state_at(Upstream::OpenAlex, t0),
        CircuitState::Open
    );

    // After 600s cooldown expires, moves to HalfOpen
    assert!(!registry.is_open_at(Upstream::OpenAlex, t0 + 600));
    assert_eq!(
        registry.state_at(Upstream::OpenAlex, t0 + 600),
        CircuitState::HalfOpen
    );
}

#[test]
fn test_request_policy_cache_flag_truth_table() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // (no_cache, refresh_cache) -> (should_read, should_write)
    let base = RequestPolicy::new()
        .with_no_cache(false)
        .with_refresh_cache(false);
    assert!(base.should_read_cache() && base.should_write_cache());

    let refreshed = base.with_refresh_cache(true);
    assert!(
        !refreshed.should_read_cache() && refreshed.should_write_cache(),
        "--refresh-cache skips reads but still rewrites"
    );

    let bypassed = base.with_no_cache(true);
    assert!(
        !bypassed.should_read_cache() && !bypassed.should_write_cache(),
        "--no-cache bypasses reads and writes"
    );

    let both = base.with_no_cache(true).with_refresh_cache(true);
    assert!(
        !both.should_read_cache() && !both.should_write_cache(),
        "--no-cache wins for writes when both flags are set"
    );

    // cache_only forbids the online leg entirely, so refresh there can
    // never rewrite: reads are off and nothing may be fetched.
    let cache_only = RequestPolicy::cache_only().with_refresh_cache(true);
    assert!(!cache_only.should_read_cache());
    assert!(cache_only.should_write_cache());
    assert!(!cache_only.can_request_online());
}

/// Changes the process working directory for the guard's lifetime.
struct PolicyCwdGuard(std::path::PathBuf);

impl PolicyCwdGuard {
    fn enter(dir: &std::path::Path) -> Self {
        let original = std::env::current_dir().unwrap();
        std::env::set_current_dir(dir).unwrap();
        Self(original)
    }
}

impl Drop for PolicyCwdGuard {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.0);
    }
}

#[test]
fn test_request_policy_default_under_nocfg_ignores_cache_config() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let global = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let _cwd = PolicyCwdGuard::enter(project.path());
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    std::fs::write(global.path().join("config.toml"), "enable_cache = true\n").unwrap();

    let nocfg = crate::config::TestNocfgGuard::set(true);
    let policy = RequestPolicy::default();
    assert!(!policy.allow_ai, "--nocfg disables AI");
    assert!(
        policy.no_cache,
        "--nocfg ignores enable_cache=true, so the cache stays off \
         (an explicit --cache re-enables it; see cli flag tests)"
    );
    assert!(!policy.should_read_cache() && !policy.should_write_cache());
    drop(nocfg);

    let _nocfg = crate::config::TestNocfgGuard::set(false);
    let policy = RequestPolicy::default();
    assert!(
        !policy.no_cache,
        "without --nocfg the config enables the cache"
    );
    assert!(policy.should_read_cache() && policy.should_write_cache());
}

#[tokio::test]
async fn test_cli_refresh_and_no_cache_flags_drive_global_policy() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let _cwd = PolicyCwdGuard::enter(work.path());
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _policy = TestGlobalPolicyGuard::set_no_cache(false);
    let args = |parts: &[&str]| -> Vec<String> { parts.iter().map(|s| s.to_string()).collect() };

    crate::cli::run_cli_with_args(&args(&["dider", "--refresh-cache", "config", "show"]))
        .await
        .unwrap();
    let policy = current_policy();
    assert!(policy.refresh_cache && !policy.no_cache);
    assert!(
        !policy.should_read_cache() && policy.should_write_cache(),
        "--refresh-cache: bypass the read, rewrite the entry"
    );

    crate::cli::run_cli_with_args(&args(&[
        "dider",
        "--refresh-cache",
        "--no-cache",
        "config",
        "show",
    ]))
    .await
    .unwrap();
    let policy = current_policy();
    assert!(policy.refresh_cache && policy.no_cache);
    assert!(
        !policy.should_read_cache() && !policy.should_write_cache(),
        "--no-cache also suppresses the refresh write"
    );

    crate::cli::run_cli_with_args(&args(&["dider", "--cache", "config", "show"]))
        .await
        .unwrap();
    assert!(!current_policy().no_cache, "--cache re-enables the cache");
}
