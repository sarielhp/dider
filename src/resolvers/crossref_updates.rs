//! Crossref works records and their publisher update relationships.
//!
//! A Crossref works record (`api.crossref.org/works/{doi}`) lists the notices
//! that update it under `updated-by` (retraction, correction, erratum,
//! expression of concern, withdrawal, ...), and a notice lists the works it
//! updates under `update-to`. Each relation carries the notice `DOI`, a
//! `type`, an `updated` date object and a `source` (`publisher` or
//! `retraction-watch`, since Crossref merged the Retraction Watch database).
//!
//! [`CrossrefWorks`] memoizes one works lookup per DOI for the whole process,
//! so the Crossref resolver and the audit retraction check share one request.

use crate::matcher::Matcher;
use reqwest::Client;
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, LazyLock};
use tokio::sync::{Mutex, OnceCell};

/// Bib field in which `dider audit` records publisher update notices.
pub const UPDATE_FIELD: &str = "dider_update";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateSeverity {
    /// The work should not be cited as valid (retraction, withdrawal, concern).
    Serious,
    /// The work stands but has an amendment (correction, erratum, ...).
    Informational,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateKind {
    Retraction,
    PartialRetraction,
    Withdrawal,
    Removal,
    ExpressionOfConcern,
    Correction,
    Corrigendum,
    Erratum,
    Addendum,
    Reinstatement,
}

const KIND_NAMES: [(UpdateKind, &str); 10] = [
    (UpdateKind::Retraction, "retraction"),
    (UpdateKind::PartialRetraction, "partial_retraction"),
    (UpdateKind::Withdrawal, "withdrawal"),
    (UpdateKind::Removal, "removal"),
    (UpdateKind::ExpressionOfConcern, "expression_of_concern"),
    (UpdateKind::Correction, "correction"),
    (UpdateKind::Corrigendum, "corrigendum"),
    (UpdateKind::Erratum, "erratum"),
    (UpdateKind::Addendum, "addendum"),
    (UpdateKind::Reinstatement, "reinstatement"),
];

impl UpdateKind {
    /// Maps a Crossref update `type` (any case, `-`/space/`_` separated).
    /// Types that say nothing about validity (`new_version`, ...) are `None`.
    pub fn from_crossref(raw: &str) -> Option<Self> {
        let norm = raw.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        KIND_NAMES
            .iter()
            .find(|(_, name)| *name == norm)
            .map(|(kind, _)| *kind)
    }

    pub fn severity(self) -> UpdateSeverity {
        match self {
            UpdateKind::Retraction
            | UpdateKind::PartialRetraction
            | UpdateKind::Withdrawal
            | UpdateKind::Removal
            | UpdateKind::ExpressionOfConcern => UpdateSeverity::Serious,
            _ => UpdateSeverity::Informational,
        }
    }

    /// Upper-case token used in the bib field, e.g. `EXPRESSION_OF_CONCERN`.
    pub fn token(self) -> String {
        KIND_NAMES
            .iter()
            .find(|(kind, _)| *kind == self)
            .map(|(_, name)| name.to_ascii_uppercase())
            .unwrap_or_default()
    }

    /// Human-readable label, e.g. `EXPRESSION OF CONCERN`.
    pub fn label(self) -> String {
        self.token().replace('_', " ")
    }

    fn from_token(token: &str) -> Option<Self> {
        Self::from_crossref(token)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateRelation {
    /// The cited work is updated by the notice `notice_doi`.
    UpdatedBy,
    /// The cited DOI is itself a notice that updates the work `notice_doi`.
    NoticeFor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateNotice {
    pub kind: UpdateKind,
    pub relation: UpdateRelation,
    /// For `UpdatedBy` the notice DOI; for `NoticeFor` the updated work.
    pub doi: Option<String>,
    /// `YYYY`, `YYYY-MM` or `YYYY-MM-DD`.
    pub date: Option<String>,
    /// Crossref sources (`publisher`, `retraction-watch`), deduplicated.
    pub sources: Vec<String>,
}

impl UpdateNotice {
    /// A notice the cited work received is serious when its kind is; citing a
    /// notice itself is informational.
    pub fn severity(&self) -> UpdateSeverity {
        match self.relation {
            UpdateRelation::UpdatedBy => self.kind.severity(),
            UpdateRelation::NoticeFor => UpdateSeverity::Informational,
        }
    }

    pub fn is_serious(&self) -> bool {
        self.severity() == UpdateSeverity::Serious
    }

    /// One-line description: `RETRACTION notice 10.x/y (2010-02-06, via retraction-watch)`.
    pub fn describe(&self) -> String {
        let doi = self.doi.as_deref().unwrap_or("(no DOI)");
        let head = match self.relation {
            UpdateRelation::UpdatedBy => format!("{} notice {doi}", self.kind.label()),
            UpdateRelation::NoticeFor => {
                format!(
                    "this DOI is itself a {} notice for {doi}",
                    self.kind.label()
                )
            }
        };
        let mut meta: Vec<String> = self.date.iter().cloned().collect();
        if !self.sources.is_empty() {
            meta.push(format!("via {}", self.sources.join(", ")));
        }
        if meta.is_empty() {
            head
        } else {
            format!("{head} ({})", meta.join(", "))
        }
    }
}

/// Extracts the update notices of a Crossref works `message` object. Absent
/// or malformed fields are skipped; duplicates reported by several sources
/// are merged. Serious notices come first, then by date.
pub fn parse_update_notices(message: &Value) -> Vec<UpdateNotice> {
    let own_doi = message
        .get("DOI")
        .and_then(Value::as_str)
        .map(Matcher::clean_doi)
        .unwrap_or_default();
    let mut notices: Vec<UpdateNotice> = Vec::new();
    for item in relation_items(message, "updated-by") {
        if let Some(n) = parse_relation_item(item, UpdateRelation::UpdatedBy) {
            merge_notice(&mut notices, n);
        }
    }
    for item in relation_items(message, "update-to") {
        let Some(mut n) = parse_relation_item(item, UpdateRelation::NoticeFor) else {
            continue;
        };
        // Some publishers retract in place: the work's `update-to` names itself.
        if n.doi.as_deref().map(Matcher::clean_doi).as_deref() == Some(own_doi.as_str()) {
            n.relation = UpdateRelation::UpdatedBy;
        }
        merge_notice(&mut notices, n);
    }
    notices.sort_by_key(|n| (!n.is_serious(), n.date.clone()));
    notices
}

fn relation_items<'a>(message: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    message
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn parse_relation_item(item: &Value, relation: UpdateRelation) -> Option<UpdateNotice> {
    let kind = UpdateKind::from_crossref(item.get("type")?.as_str()?)?;
    let doi = item
        .get("DOI")
        .and_then(Value::as_str)
        .map(sanitize_token)
        .filter(|d| !d.is_empty());
    let sources = item
        .get("source")
        .and_then(Value::as_str)
        .map(sanitize_token)
        .filter(|s| !s.is_empty())
        .into_iter()
        .collect();
    Some(UpdateNotice {
        kind,
        relation,
        doi,
        date: item.get("updated").and_then(parse_update_date),
        sources,
    })
}

fn merge_notice(notices: &mut Vec<UpdateNotice>, new: UpdateNotice) {
    let same = |n: &UpdateNotice| {
        n.kind == new.kind
            && n.relation == new.relation
            && n.doi.as_deref().map(Matcher::clean_doi)
                == new.doi.as_deref().map(Matcher::clean_doi)
    };
    let Some(existing) = notices.iter_mut().find(|n| same(n)) else {
        notices.push(new);
        return;
    };
    for s in new.sources {
        if !existing.sources.contains(&s) {
            existing.sources.push(s);
        }
    }
    if existing.date.is_none() {
        existing.date = new.date;
    }
}

/// Reads a Crossref date object: `date-parts` first, then `date-time`.
fn parse_update_date(updated: &Value) -> Option<String> {
    let parts: Vec<i64> = updated
        .pointer("/date-parts/0")
        .and_then(Value::as_array)
        .map(|a| a.iter().map_while(Value::as_i64).collect())
        .unwrap_or_default();
    if let Some(&year) = parts.first()
        && (1000..=9999).contains(&year)
    {
        let mut out = year.to_string();
        for p in parts.iter().skip(1).take(2) {
            let _ = write!(out, "-{p:02}");
        }
        return Some(out);
    }
    let dt = updated.get("date-time")?.as_str()?;
    let day = dt.get(..10)?;
    let ok = day.bytes().enumerate().all(|(i, b)| match i {
        4 | 7 => b == b'-',
        _ => b.is_ascii_digit(),
    });
    ok.then(|| day.to_string())
}

/// Removes characters that would break the field grammar or BibTeX braces.
fn sanitize_token(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '{' | '}' | '%' | '\\' | '"'))
        .collect()
}

const NOTICE_FOR_SUFFIX: &str = "_NOTICE_FOR";

const CHECKED_DOI_PREFIX: &str = "for:";

/// Serializes notices for the `dider_update` field, ending with the DOI
/// whose Crossref record they were read from:
/// `RETRACTION doi:10.x/y date:2010-02-06 via:retraction-watch; CORRECTION doi:...; for:10.a/b`.
pub fn encode_update_field(checked_doi: &str, notices: &[UpdateNotice]) -> String {
    let checked = format!("{CHECKED_DOI_PREFIX}{}", checked_doi_token(checked_doi));
    notices
        .iter()
        .map(|n| {
            let mut parts = vec![match n.relation {
                UpdateRelation::UpdatedBy => n.kind.token(),
                UpdateRelation::NoticeFor => format!("{}{NOTICE_FOR_SUFFIX}", n.kind.token()),
            }];
            if let Some(d) = &n.doi {
                parts.push(format!("doi:{}", sanitize_token(d)));
            }
            if let Some(d) = &n.date {
                parts.push(format!("date:{}", sanitize_token(d)));
            }
            if !n.sources.is_empty() {
                parts.push(format!("via:{}", n.sources.join(",")));
            }
            parts.join(" ")
        })
        .chain(std::iter::once(checked))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Normal form of a DOI in the `for:` item (cleaned, lower case, sanitized).
fn checked_doi_token(doi: &str) -> String {
    sanitize_token(&Matcher::clean_doi(doi))
}

/// True when a recorded `dider_update` field was computed for `doi`: its
/// `for:` item names the same DOI. A field without one, or one recorded
/// for another DOI, is stale.
pub fn update_field_is_for(value: &str, doi: &str) -> bool {
    let current = checked_doi_token(doi);
    !current.is_empty()
        && value
            .replace('\\', "")
            .split_whitespace()
            .filter_map(|t| t.strip_prefix(CHECKED_DOI_PREFIX))
            .any(|t| t.strip_suffix(';').unwrap_or(t) == current)
}

/// Parses a `dider_update` field written by [`encode_update_field`]. Items
/// end at a token closing with `;`, so a wrapped field still parses; BibTeX
/// escapes (`\_`) are undone and unrecognized items (including the trailing
/// `for:` item) are skipped.
pub fn decode_update_field(value: &str) -> Vec<UpdateNotice> {
    let unescaped = value.replace('\\', "");
    let mut notices = Vec::new();
    let mut current: Option<UpdateNotice> = None;
    let mut skipping = false;
    for raw in unescaped.split_whitespace() {
        let (token, ends_item) = match raw.strip_suffix(';') {
            Some(t) => (t, true),
            None => (raw, false),
        };
        if let Some(notice) = current.as_mut() {
            apply_update_token(notice, token);
        } else if !skipping {
            current = decode_update_head(token);
            skipping = current.is_none();
        }
        if ends_item {
            notices.extend(current.take());
            skipping = false;
        }
    }
    notices.extend(current);
    notices
}

/// The `dider_update` value an entry with DOI `doi` should carry after
/// absorbing a duplicate whose field is `incoming`. Returns `None` when
/// nothing changes: `incoming` was recorded for another DOI, or `own`
/// already holds all of its notices. A missing or stale `own` field is
/// replaced by `incoming`; otherwise the notices are united, `own`'s first.
pub fn united_update_field(own: Option<&str>, incoming: &str, doi: &str) -> Option<String> {
    if !update_field_is_for(incoming, doi) {
        return None;
    }
    let Some(own) = own.filter(|v| update_field_is_for(v, doi)) else {
        return Some(incoming.to_string());
    };
    let mut notices = decode_update_field(own);
    let before = notices.len();
    for n in decode_update_field(incoming) {
        if !notices.contains(&n) {
            notices.push(n);
        }
    }
    (notices.len() > before).then(|| encode_update_field(doi, &notices))
}

fn decode_update_head(head: &str) -> Option<UpdateNotice> {
    let (kind_token, relation) = match head.strip_suffix(NOTICE_FOR_SUFFIX) {
        Some(k) => (k, UpdateRelation::NoticeFor),
        None => (head, UpdateRelation::UpdatedBy),
    };
    Some(UpdateNotice {
        kind: UpdateKind::from_token(kind_token)?,
        relation,
        doi: None,
        date: None,
        sources: Vec::new(),
    })
}

fn apply_update_token(notice: &mut UpdateNotice, token: &str) {
    if let Some(v) = token.strip_prefix("doi:") {
        notice.doi = Some(v.to_string());
    } else if let Some(v) = token.strip_prefix("date:") {
        notice.date = Some(v.to_string());
    } else if let Some(v) = token.strip_prefix("via:") {
        notice.sources = v
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
    }
}

/// Builds the Crossref works URL; the DOI is percent-encoded per path segment.
pub(crate) fn works_url(clean_doi: &str) -> anyhow::Result<String> {
    anyhow::ensure!(
        crate::matcher::DOI_OK.is_match(clean_doi)
            && !clean_doi.split('/').any(|s| s == "." || s == ".."),
        "refusing malformed DOI: {clean_doi:?}"
    );
    let mut u = reqwest::Url::parse("https://api.crossref.org/works/")?;
    u.path_segments_mut()
        .map_err(|_| anyhow::anyhow!("cannot mutate path segments"))?
        .pop_if_empty()
        .extend(clean_doi.split('/'));
    Ok(u.to_string())
}

/// Fetches the `message` object of a Crossref works record through the shared
/// transport (HTTP cache, offline policy, Crossref pacing, circuit breaker).
/// `Ok(None)` is a definitive 404 (e.g. a DataCite DOI); an offline cache
/// miss, a network failure or an unparsable body is an `Err`.
pub(crate) async fn fetch_work_message(
    client: &Client,
    clean_doi: &str,
    cache: &crate::http_cache::HttpCache,
    policy: crate::transport::RequestPolicy,
) -> anyhow::Result<Option<Value>> {
    let url = works_url(clean_doi)?;
    let bytes = crate::transport::cached_get_full(
        client,
        &url,
        "crossref",
        None,
        None,
        cache,
        Some(policy),
    )
    .await?;
    let Some(bytes) = bytes else {
        anyhow::ensure!(
            policy.can_request_online(),
            "offline: Crossref record for {clean_doi} is not in the local cache"
        );
        return Ok(None);
    };
    let mut body: Value = serde_json::from_slice(&bytes)?;
    match body.get_mut("message").map(Value::take) {
        Some(message) if message.is_object() => Ok(Some(message)),
        _ => anyhow::bail!("Crossref response for {clean_doi} has no message object"),
    }
}

/// Outcome of a memoized works lookup.
#[derive(Debug, Clone)]
pub enum WorkLookup {
    Found(Arc<Value>),
    /// Crossref answered 404: it holds no record (and no notices) for the DOI.
    NotFound,
    /// Offline, timeout, rate limit, malformed DOI or bad response.
    Unavailable,
}

type WorkCell = Arc<OnceCell<Option<Arc<Value>>>>;

/// Process-wide memo of Crossref works records keyed by cleaned DOI.
/// Definitive answers are kept; failures are retried by the next caller.
#[derive(Clone, Default)]
pub struct CrossrefWorks {
    entries: Arc<Mutex<HashMap<String, WorkCell>>>,
}

static GLOBAL_WORKS: LazyLock<CrossrefWorks> = LazyLock::new(CrossrefWorks::default);

impl CrossrefWorks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn global() -> &'static Self {
        &GLOBAL_WORKS
    }

    pub async fn lookup(&self, client: &Client, doi: &str) -> WorkLookup {
        let clean = Matcher::clean_doi(doi);
        if clean.is_empty() || !crate::matcher::DOI_OK.is_match(&clean) {
            return WorkLookup::Unavailable;
        }
        let cell = {
            let mut map = self.entries.lock().await;
            map.entry(clean.clone()).or_default().clone()
        };
        let result = cell
            .get_or_try_init(|| async {
                let policy = crate::transport::current_policy();
                let cache = crate::http_cache::global_cache();
                fetch_work_message(client, &clean, cache, policy)
                    .await
                    .map(|m| m.map(Arc::new))
            })
            .await;
        match result {
            Ok(Some(message)) => WorkLookup::Found(Arc::clone(message)),
            Ok(None) => WorkLookup::NotFound,
            Err(_) => {
                self.entries.lock().await.remove(&clean);
                WorkLookup::Unavailable
            }
        }
    }

    /// Records a works record already received from a Crossref search (its
    /// items are full works records), so a later lookup of the same DOI
    /// costs no request. An existing or in-flight answer is kept.
    pub async fn remember(&self, message: &Value) {
        let Some(doi) = message.get("DOI").and_then(Value::as_str) else {
            return;
        };
        let clean = Matcher::clean_doi(doi);
        if clean.is_empty() || !crate::matcher::DOI_OK.is_match(&clean) {
            return;
        }
        let cell = self.entries.lock().await.entry(clean).or_default().clone();
        let _ = cell.set(Some(Arc::new(message.clone())));
    }

    /// Pre-seeds a definitive answer (`None` = HTTP 404) for tests.
    #[cfg(test)]
    pub(crate) async fn seed(&self, doi: &str, message: Option<Value>) {
        let cell = Arc::new(OnceCell::new());
        cell.set(message.map(Arc::new)).expect("fresh cell");
        self.entries
            .lock()
            .await
            .insert(Matcher::clean_doi(doi), cell);
    }
}

#[cfg(test)]
#[path = "crossref_updates_tests.rs"]
mod tests;
