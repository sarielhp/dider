//! Publisher update notices for `dider audit`: retractions, withdrawals and
//! expressions of concern (serious) and corrections or errata
//! (informational), read from the Crossref works record of each verified DOI.
//! Child module of `commands::audit`; the data model lives there.
//!
//! Re-run rule for the `dider_update` field: a definitive Crossref answer
//! rewrites it (or removes it when there are no notices); when Crossref is
//! unavailable (offline, timeout, rate limit) the recorded notices are kept
//! and reported as carried over, so a serious flag is never silently erased.

use super::{AuditStatus, AuditedItem};
use crate::matcher::Matcher;
use crate::resolvers::crossref_updates::{
    CrossrefWorks, UPDATE_FIELD, UpdateNotice, WorkLookup, decode_update_field,
    encode_update_field, parse_update_notices,
};
use std::sync::Arc;

/// What the audit knows about an entry's publisher update notices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateCheck {
    /// No check ran and nothing was recorded.
    #[default]
    NotChecked,
    /// Crossref answered during this run.
    Checked(Vec<UpdateNotice>),
    /// Crossref was not consulted or not reachable; the notices are the
    /// ones an earlier audit recorded in `dider_update`.
    Carried(Vec<UpdateNotice>),
}

impl UpdateCheck {
    pub fn notices(&self) -> &[UpdateNotice] {
        match self {
            UpdateCheck::NotChecked => &[],
            UpdateCheck::Checked(n) | UpdateCheck::Carried(n) => n,
        }
    }

    pub fn is_carried(&self) -> bool {
        matches!(self, UpdateCheck::Carried(_))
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
pub(super) fn crossref_requested(sources: Option<&str>) -> bool {
    sources.is_none_or(|s| {
        s.split(',')
            .any(|x| x.trim().eq_ignore_ascii_case("crossref"))
    })
}

fn checkable_doi(item: &AuditedItem) -> Option<String> {
    if !matches!(item.status, AuditStatus::Verified { .. }) {
        return None;
    }
    let doi = Matcher::clean_doi(item.entry.fields.get("doi")?);
    let foreign = NON_CROSSREF_PREFIXES.iter().any(|p| doi.starts_with(p));
    (!doi.is_empty() && !foreign).then_some(doi)
}

/// Starting point before any lookup: a demoted (hallucinated) DOI has no
/// valid notices; otherwise whatever an earlier audit recorded is carried.
fn initial_check(item: &AuditedItem) -> UpdateCheck {
    if matches!(item.status, AuditStatus::Hallucination(_)) {
        return UpdateCheck::Checked(Vec::new());
    }
    match item.entry.fields.get(UPDATE_FIELD) {
        Some(v) => UpdateCheck::Carried(decode_update_field(v)),
        None => UpdateCheck::NotChecked,
    }
}

/// Looks up the Crossref works record of every verified DOI (one memoized
/// request per DOI, shared with the Crossref resolver) and records its
/// update notices on the item.
pub(super) async fn check_publisher_updates(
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
    while let Some(joined) = join_set.join_next().await {
        let Ok((idx, lookup)) = joined else {
            continue;
        };
        match lookup {
            WorkLookup::Found(message) => {
                items[idx].updates = UpdateCheck::Checked(parse_update_notices(&message));
            }
            WorkLookup::NotFound => items[idx].updates = UpdateCheck::Checked(Vec::new()),
            WorkLookup::Unavailable => {}
        }
    }
}

/// Writes (or clears) the `dider_update` field after a definitive check;
/// carried notices leave the recorded field byte-identical.
pub(super) fn stamp_update_field(item: &mut AuditedItem) {
    let UpdateCheck::Checked(notices) = &item.updates else {
        return;
    };
    if notices.is_empty() {
        item.entry.fields.remove(UPDATE_FIELD);
    } else {
        item.entry
            .fields
            .insert(UPDATE_FIELD.to_string(), encode_update_field(notices));
    }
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
    s.push_str(&format!(
        "%% dider-audit: [PUBLISHER NOTICE: {}]\n",
        first.kind.label()
    ));
    for n in notices {
        let line = super::output::sanitize_banner_text(&n.describe());
        s.push_str(&format!("%% dider-audit: {line}\n"));
    }
    if check.is_carried() {
        s.push_str(
            "%% dider-audit: Recorded by an earlier audit; Crossref was not consulted this run.\n",
        );
    }
    let action = if serious {
        "Do not cite as valid work; cite the notice or replace the reference."
    } else {
        "Check the notice; cite it alongside the work where relevant."
    };
    s.push_str(&format!("%% dider-audit: Action: {action}\n"));
    if serious {
        s.push_str(NOTICE_SEPARATOR);
        s.push('\n');
    }
    Some(s)
}
