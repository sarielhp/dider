//! Tests for TUI `✓` / `✗` / `?` menu indicators, header badges, status strip, and `R` report overlay.

use super::super::app::{App, AppAction};
use super::super::workspace::LocalWorkspace;
use crate::report_cache::{CachedReport, ReportStatus, fingerprint_file, save_report};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn render_text(app: &App, width: u16, height: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|f| super::super::ui::draw(f, app)).unwrap();
    let buf = term.backend().buffer();
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol())
        .collect()
}

#[test]
fn test_tui_menu_indicators_and_report_overlay_for_audit_and_rekey() {
    let _lock = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let cache_dir = dir.path().join("reports");
    let _cache_env = crate::config::TestEnvGuard::set("DIDER_REPORT_CACHE_DIR", &cache_dir);

    let tex = dir.path().join("paper.tex");
    let bib = dir.path().join("refs.bib");
    std::fs::write(&tex, "\\cite{a}\n\\bibliography{refs}\n").unwrap();
    std::fs::write(&bib, "@misc{a, title={A}}\n").unwrap();

    save_report(&CachedReport::new(
        "clean_audit",
        &bib,
        ReportStatus::Failed,
        "FAIL · 1 hallucination".to_string(),
        "dider clean audit refs.bib".to_string(),
        vec![fingerprint_file(&bib).unwrap()],
        vec![
            "Counts: 1 total, 0 verified, 1 hallucination(s)".to_string(),
            "  [a] fabricated DOI 10.1000/bad".to_string(),
        ],
    ));
    save_report(&CachedReport::new(
        "latex_rekey",
        &tex,
        ReportStatus::Passed,
        "PASSED · all keys already up to date".to_string(),
        "dider latex rekey paper.tex".to_string(),
        vec![
            fingerprint_file(&tex).unwrap(),
            fingerprint_file(&bib).unwrap(),
        ],
        vec!["Key style: specs".to_string()],
    ));

    let ws = LocalWorkspace::scan(dir.path());
    let mut app = App::new(ws);
    let screen = render_text(&app, 110, 30);
    assert!(screen.contains("✗ Audit paper bibliography"), "{screen}");
    assert!(screen.contains("✓ Re-key paper .bib"), "{screen}");
    assert!(screen.contains("✗ FAIL"), "{screen}");
    assert!(screen.contains("FAIL · 1 hallucination"), "{screen}");
    assert!(screen.contains("[R] Full Report"), "{screen}");
    assert!(screen.contains("R:Report"), "{screen}");

    // Open full-screen Report overlay with 'R'
    app.handle_key(key(KeyCode::Char('R')));
    assert!(app.show_report);
    let overlay = render_text(&app, 110, 30);
    assert!(overlay.contains("Report: refs.bib (audit)"), "{overlay}");
    assert!(overlay.contains("fabricated DOI 10.1000/bad"), "{overlay}");
    assert_eq!(app.handle_key(key(KeyCode::Char('q'))), AppAction::Continue);
    assert!(!app.show_report);

    // Move to Re-key and open its report
    app.handle_key(key(KeyCode::Char('j')));
    let rekey_screen = render_text(&app, 110, 30);
    assert!(rekey_screen.contains("Last rekey"), "{rekey_screen}");
    assert!(rekey_screen.contains("✓ PASSED"), "{rekey_screen}");

    // Modify refs.bib -> both audit and rekey flip to '?' stale indicators
    std::fs::write(&bib, "@misc{a, title={Edited}}\n").unwrap();
    app.refresh_workspace(dir.path());
    let stale_screen = render_text(&app, 130, 30);
    assert!(
        stale_screen.contains("? Audit paper bibliography"),
        "{stale_screen}"
    );
    assert!(
        stale_screen.contains("? Re-key paper .bib"),
        "{stale_screen}"
    );
    assert!(stale_screen.contains("? STALE"), "{stale_screen}");
    assert!(stale_screen.contains("changed: refs.bib"), "{stale_screen}");
}
