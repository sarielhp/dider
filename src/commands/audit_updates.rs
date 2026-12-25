//! Publisher update notices for `dider audit`: retractions, withdrawals and
//! expressions of concern (serious) and corrections or errata
//! (informational), read from the Crossref works record of each verified DOI.
//! Child module of `commands::audit`; the data model lives there.
//!
//! Re-run rule for the `dider_update` field: a definitive Crossref answer
//! rewrites it (or removes it when there are no notices). The field ends
//! with a `for:<doi>` item naming the DOI it was read for. When the entry
//! still has that DOI but no definitive answer arrives (Crossref offline,
//! rate limited, not requested, or the entry not checkable this run) the
//! recorded notices are kept and reported as carried over, so a serious
//! flag is never silently erased. A field recorded for another DOI, or for
//! an entry that no longer has one, is stale and removed.

use super::{AuditStatus, AuditedItem};
use crate::matcher::Matcher;
use crate::resolvers::crossref_updates::{
    CrossrefWorks, UPDATE_FIELD, UpdateNotice, WorkLookup, decode_update_field,
    encode_update_field, parse_update_notices, update_field_is_for,
};
use std::fmt::Write as _;
use std::sync::Arc;

/// What the audit knows about an entry's publisher update notices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateCheck {
    /// No check ran and nothing valid was recorded.
    #[default]
    NotChecked,
    /// Crossref answered during this run.
    Checked(Vec<UpdateNotice>),
    /// Not re-checked this run (Crossref not requested or the entry not
    /// checkable); the notices an earlier audit recorded for the entry's
    /// current DOI in `dider_update`.
    Carried(Vec<UpdateNotice>),
    /// The Crossref lookup failed this run (offline, timeout, rate limit,
    /// server error); holds the recorded notices for the DOI, if any.
    Unavailable(Vec<UpdateNotice>),
}

impl UpdateCheck {
    pub fn notices(&self) -> &[UpdateNotice] {
        match self {
            UpdateCheck::NotChecked => &[],
            UpdateCheck::Checked(n) | UpdateCheck::Carried(n) | UpdateCheck::Unavailable(n) => n,
        }
    }

    pub fn is_carried(&self) -> bool {
        matches!(self, UpdateCheck::Carried(_) | UpdateCheck::Unavailable(_))
    }

    /// True when the Crossref lookup for this entry failed this run.
    pub fn lookup_failed(&self) -> bool {
        matches!(self, UpdateCheck::Unavailable(_))
    }

    /// Why recorded notices are shown without a fresh answer, if they are.
    pub fn carry_note(&self) -> Option<&'static str> {
        match self {
            UpdateCheck::Carried(_) => {
                Some("Recorded by an earlier audit; not re-checked this run.")
            }
            UpdateCheck::Unavailable(_) => {
                Some("Recorded by an earlier audit; Crossref was unavailable this run.")
            }
            _ => None,
        }
    }

    pub fn has_serious(&self) -> bool {
        self.notices().iter().any(UpdateNotice::is_serious)
    }
}

/// DOI prefixes registered outside Crossref (DataCite: arXiv, Zenodo), for
/// which Crossref can only answer 404.
const NON_CROSSREF_PREFIXES: &[&str] = &["10.48550/", "10.5281/"];

/// The check runs when Crossref is among the requested sources (it is in
/// the default list).
pub(crate) fn crossref_requested(sources: Option<&str>) -> bool {
    sources.is_none_or(|s| {
        s.split(',')
            .any(|x| x.trim().eq_ignore_ascii_case("crossref"))
    })
}

fn checkable_doi(item: &AuditedItem) -> Option<String> {
    if item.cached_audit || !matches!(item.status, AuditStatus::Verified { .. }) {
        return None;
    }
    let doi = Matcher::clean_doi(item.entry.fields.get("doi")?);
    let foreign = NON_CROSSREF_PREFIXES.iter().any(|p| doi.starts_with(p));
    (!doi.is_empty() && !foreign).then_some(doi)
}

/// Starting point before any lookup: a demoted (hallucinated) DOI has no
/// valid notices; notices recorded for the entry's current DOI are carried;
/// a field recorded for another DOI (or none) is ignored and later removed.
fn initial_check(item: &AuditedItem) -> UpdateCheck {
    if matches!(item.status, AuditStatus::Hallucination(_)) {
        return UpdateCheck::Checked(Vec::new());
    }
    let fields = &item.entry.fields;
    match (fields.get(UPDATE_FIELD), fields.get("doi")) {
        (Some(v), Some(doi)) if update_field_is_for(v, doi) => {
            UpdateCheck::Carried(decode_update_field(v))
        }
        _ => UpdateCheck::NotChecked,
    }
}

/// Looks up the Crossref works record of every verified DOI (one memoized
/// request per DOI, shared with the Crossref resolver) and records its
/// update notices on the item.
pub(crate) async fn check_publisher_updates(
    items: &mut [AuditedItem],
    client: Arc<reqwest::Client>,
    works: &CrossrefWorks,
    threads: usize,
    enabled: bool,
) {
    let mut join_set = tokio::task::JoinSet::new();
    let sem = Arc::new(tokio::sync::Semaphore::new(threads.max(1)));
    for (idx, item) in items.iter_mut().enumerate() {
        item.updates = initial_check(item);
        let Some(doi) = checkable_doi(item).filter(|_| enabled) else {
            continue;
        };
        let (sem, client, works) = (sem.clone(), client.clone(), works.clone());
        join_set.spawn(async move {
            let Ok(_permit) = sem.acquire().await else {
                return (idx, WorkLookup::Unavailable);
            };
            (idx, works.lookup(&client, &doi).await)
        });
    }
    let to_check = join_set.len();
    let spinner = (to_check > 0)
        .then(|| {
            crate::Spinner::new_interactive(format!("Checking publisher updates (0/{to_check})..."))
        })
        .flatten();
    let mut done = 0usize;
    while let Some(joined) = join_set.join_next().await {
        let Ok((idx, lookup)) = joined else {
            continue;
        };
        done += 1;
        if let Some(sp) = spinner.as_ref() {
            sp.set_message(format!("Checking publisher updates ({done}/{to_check})..."));
        }
        let updates = &mut items[idx].updates;
        *updates = match lookup {
            WorkLookup::Found(message) => UpdateCheck::Checked(parse_update_notices(&message)),
            WorkLookup::NotFound => UpdateCheck::Checked(Vec::new()),
            WorkLookup::Unavailable => UpdateCheck::Unavailable(updates.notices().to_vec()),
        };
    }
    if let Some(mut sp) = spinner {
        sp.success(format!("Checked publisher updates for {to_check} DOI(s)"));
    }
}

/// Writes the `dider_update` field after a definitive check, leaves carried
/// notices byte-identical, and removes the field in every other case (no
/// notices, or a stale field recorded for another DOI).
pub(super) fn stamp_update_field(item: &mut AuditedItem) {
    let fields = &mut item.entry.fields;
    match &item.updates {
        UpdateCheck::Carried(n) | UpdateCheck::Unavailable(n) if !n.is_empty() => {}
        UpdateCheck::Checked(n) if !n.is_empty() => {
            let doi = fields.get("doi").cloned().unwrap_or_default();
            fields.insert(UPDATE_FIELD.to_string(), encode_update_field(&doi, n));
        }
        _ => {
            fields.remove(UPDATE_FIELD);
        }
    }
}

/// Report line for verified DOIs whose Crossref lookup failed this run, so
/// an unchecked entry is not mistaken for one without notices.
pub(crate) fn unavailable_summary(items: &[AuditedItem]) -> Option<String> {
    let failed = items.iter().filter(|a| a.updates.lookup_failed()).count();
    (failed > 0).then(|| {
        let (noun, verb) = if failed == 1 {
            ("DOI", "was")
        } else {
            ("DOIs", "were")
        };
        format!(
            "{failed} verified {noun} {verb} not checked for publisher notices \
             (Crossref unavailable); re-run the audit later."
        )
    })
}

const NOTICE_SEPARATOR: &str =
    "%% dider-audit: !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!";

/// Comment banner written above an entry with update notices. Serious
/// notices get the `!` separators of the hallucination banner; every line
/// carries the audit sentinel so the next run drops exactly these lines.
pub(super) fn format_update_banner(check: &UpdateCheck) -> Option<String> {
    let notices = check.notices();
    let first = notices.first()?;
    let serious = first.is_serious();
    let mut s = String::new();
    if serious {
        s.push_str(NOTICE_SEPARATOR);
        s.push('\n');
    }
    let _ = writeln!(
        s,
        "%% dider-audit: [PUBLISHER NOTICE: {}]",
        first.kind.label()
    );
    for n in notices {
        let line = super::output::sanitize_banner_text(&n.describe());
        let _ = writeln!(s, "%% dider-audit: {line}");
    }
    if let Some(note) = check.carry_note() {
        let _ = writeln!(s, "%% dider-audit: {note}");
    }
    let action = if serious {
        "Do not cite as valid work; cite the notice or replace the reference."
    } else {
        "Check the notice; cite it alongside the work where relevant."
    };
    let _ = writeln!(s, "%% dider-audit: Action: {action}");
    if serious {
        s.push_str(NOTICE_SEPARATOR);
        s.push('\n');
    }
    Some(s)
}
