//! Reset support for `dider audit`: stripping dider-generated comments and
//! audit fields so a `--reset` re-audit starts from a clean copy. Child
//! module of `commands::audit`; the data model lives there.

use crate::models::{BibDatabase, BibEntry};

pub fn clean_content_for_reset(content: &str, keep_junk: bool) -> anyhow::Result<String> {
    let (mut db, _) = crate::commands::fix::fix_and_parse(content, !keep_junk)?;
    for entry in &mut db.entries {
        reset_entry_dider_fields(entry);
    }
    drop_dider_generated_comments(&mut db);
    Ok(crate::formatter::format_bibliography_with_options(
        &db, !keep_junk,
    ))
}

/// Every comment line `dider audit` writes starts with this sentinel, so a
/// later run can drop exactly its own lines and nothing the user wrote.
pub(crate) const AUDIT_COMMENT_SENTINEL: &str = "%% dider-audit:";

const LEGACY_SECTION_SEPARATOR: &str =
    "% =============================================================================";
const LEGACY_BANNER_SEPARATOR: &str =
    "% !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!";

/// Exact section titles written by earlier dider versions (no sentinel).
static LEGACY_SECTION_TITLE_RE: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"^% [1-4]\. (?:VERIFIED & CANONICAL ENTRIES",
            r"|VERIFIED ENTRIES \(Ready for production use\)",
            r"|HISTORICAL / CLASSICAL WORKS \(<1950, Manual archive check\)",
            r"|UNVERIFIED / UNINDEXED ENTRIES \(Needs manual review\)",
            r"|SUSPECT / PROVEN HALLUCINATIONS \(Action required\)) \(\d+\)$"
        ))
        .unwrap()
    });

/// Recognizes a single comment line emitted by `dider audit` itself: any
/// line carrying [`AUDIT_COMMENT_SENTINEL`], plus the exact section
/// separator and section titles of earlier versions. Never a prefix match on
/// ordinary `%` text: every other comment is the user's and is kept verbatim.
pub(crate) fn is_dider_generated_comment_line(line: &str) -> bool {
    let line = line.trim();
    line.starts_with(AUDIT_COMMENT_SENTINEL)
        || line == LEGACY_SECTION_SEPARATOR
        || LEGACY_SECTION_TITLE_RE.is_match(line)
}

/// A parsed comment item is dider-generated when every one of its non-empty
/// lines is; comments are stored line-granular by the parser, but multi-line
/// blobs are handled too.
pub(crate) fn is_dider_generated_comment(comment: &str) -> bool {
    let mut lines = comment.lines().filter(|l| !l.trim().is_empty());
    let Some(first) = lines.next() else {
        return false;
    };
    is_dider_generated_comment_line(first) && lines.all(is_dider_generated_comment_line)
}

/// Marks the six-line hallucination banners of earlier versions: an exact
/// `!` separator, an exact `[HALLUCINATION: ...]` tag, the cited line, one
/// detail line, the action line and a closing exact separator. Only that
/// complete shape is recognized; a lone line of the same text is kept.
fn mark_legacy_banners(comments: &[String], drop: &mut [bool]) {
    const TAGS: [&str; 2] = [
        "% [HALLUCINATION: SEMANTIC IDENTIFIER MISMATCH]",
        "% [HALLUCINATION: FABRICATED DOI]",
    ];
    let line = |i: usize| comments[i].trim();
    for start in 0..comments.len().saturating_sub(5) {
        if line(start) == LEGACY_BANNER_SEPARATOR
            && TAGS.contains(&line(start + 1))
            && line(start + 2).starts_with("% Cited: \"")
            && line(start + 4).starts_with("% Action: ")
            && line(start + 5) == LEGACY_BANNER_SEPARATOR
        {
            drop[start..=start + 5].fill(true);
        }
    }
}

/// Drops dider-generated lines from the file-level comments and from the
/// comments attached above each entry (banners sit right above entries).
pub(crate) fn drop_dider_generated_comments(db: &mut BibDatabase) {
    retain_user_comments(&mut db.comments);
    for entry in &mut db.entries {
        retain_user_comments(&mut entry.leading_comments);
    }
}

fn retain_user_comments(comments: &mut Vec<String>) {
    let mut drop: Vec<bool> = comments
        .iter()
        .map(|c| is_dider_generated_comment(c))
        .collect();
    mark_legacy_banners(comments, &mut drop);
    let mut flags = drop.into_iter();
    comments.retain(|_| !flags.next().unwrap_or(false));
}

pub(crate) fn reset_entry_dider_fields(entry: &mut BibEntry) {
    for (wrong, orig) in [
        ("doi_wrong", "doi"),
        ("eprint_wrong", "eprint"),
        ("arxiv_wrong", "arxiv"),
    ] {
        if let Some(val) = entry.fields.remove(wrong)
            && !entry.fields.contains_key(orig)
        {
            entry.fields.insert(orig.to_string(), val);
        }
    }
    entry.fields.retain(|k, _| !k.starts_with("dider_"));
}

/// Reuses a prior `dider_audit` stamp so re-running `clean audit` (or
/// `latex preflight`) skips already-audited entries unless `--reset` is given.
/// Returns `None` for `MANUAL` entries (handled by the manual guardrail),
/// transient unreachable failures, replaced identifiers, or unparseable stamps.
pub(super) fn reuse_prior_audit(entry: &BibEntry) -> Option<super::AuditedItem> {
    let raw = entry.fields.get("dider_audit")?.trim();
    let cited_title = entry.fields.get("title").cloned().unwrap_or_default();
    if raw.eq_ignore_ascii_case("VERIFIED") {
        return Some(cached_item(
            entry,
            super::AuditStatus::Verified {
                source: "cached_audit".to_string(),
                resolved_title: cited_title,
                fixed_doi: None,
            },
            None,
        ));
    }
    if let Some(rest) = strip_prefix_ci(raw, "UNVERIFIED:") {
        let reason = rest.trim();
        if reason.is_empty()
            || reason == super::DOI_UNREACHABLE_REASON
            || reason == super::ARXIV_UNREACHABLE_REASON
        {
            return None;
        }
        return Some(cached_item(
            entry,
            super::AuditStatus::Unverified {
                reason: reason.to_string(),
            },
            None,
        ));
    }
    let rest = strip_prefix_ci(raw, "HALLUCINATION:")?;
    if !has_unfixed_wrong_id(entry) {
        return None;
    }
    let reason = parse_hallucination_stamp(rest.trim(), entry, &cited_title)?;
    let banner = Some(super::format_hallucination_banner(&reason, entry));
    Some(cached_item(
        entry,
        super::AuditStatus::Hallucination(reason),
        banner,
    ))
}

fn cached_item(
    entry: &BibEntry,
    status: super::AuditStatus,
    banner: Option<String>,
) -> super::AuditedItem {
    super::AuditedItem {
        entry: entry.clone(),
        status,
        banner,
        updates: super::UpdateCheck::default(),
        cached_audit: true,
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

fn has_unfixed_wrong_id(entry: &BibEntry) -> bool {
    let wrong_doi = entry.fields.contains_key("doi_wrong") && !entry.fields.contains_key("doi");
    let wrong_eprint =
        entry.fields.contains_key("eprint_wrong") && !entry.fields.contains_key("eprint");
    let wrong_arxiv =
        entry.fields.contains_key("arxiv_wrong") && !entry.fields.contains_key("arxiv");
    wrong_doi || wrong_eprint || wrong_arxiv
}

fn parse_hallucination_stamp(
    rest: &str,
    entry: &BibEntry,
    cited_title: &str,
) -> Option<super::HallucinationReason> {
    if let Some(inner) = strip_prefix_ci(rest, "FABRICATED_DOI (")?.strip_suffix(')') {
        let status_code = if inner.eq_ignore_ascii_case("malformed DOI syntax") {
            None
        } else {
            let code = strip_prefix_ci(inner, "HTTP ")?
                .strip_suffix(" on doi.org")?
                .parse::<u16>()
                .ok()?;
            Some(code)
        };
        let doi = entry
            .fields
            .get("doi_wrong")
            .or_else(|| entry.fields.get("doi"))
            .cloned()
            .unwrap_or_default();
        return Some(super::HallucinationReason::FabricatedDOI { doi, status_code });
    }
    let inner = strip_prefix_ci(rest, "SEMANTIC_MISMATCH (")?.strip_suffix("')")?;
    let (identifier, resolved_title) = inner.split_once(" resolves to '")?;
    Some(super::HallucinationReason::SemanticMismatch {
        identifier: identifier.to_string(),
        cited_title: cited_title.to_string(),
        resolved_title: resolved_title.to_string(),
        resolved_venue: None,
    })
}
