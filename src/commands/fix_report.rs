//! What `bibfile fix` changed and what it found but left for the user.

use crate::dedup::DedupReport;
use crate::source_cleanup::SourceReport;
use crate::title_names::TitleReport;
use crate::unicode_latex::UnicodeReport;

#[derive(Default, Debug, Clone)]
pub(crate) struct FixReport {
    pub parens_upgraded: usize,
    pub pages_fixed: usize,
    pub dois_fixed: usize,
    pub urls_fixed: usize,
    pub shortcuts_unbraced: usize,
    pub junk_fields_removed: usize,
    pub macros_resolved: Vec<String>,
    pub source: SourceReport,
    pub dedup: DedupReport,
    pub empty_fields_removed: usize,
    pub crossrefs_moved: Vec<String>,
    pub macros_reordered: bool,
    pub unicode: UnicodeReport,
    pub titles: TitleReport,
    /// `(entry, surname)` for each hyphenated surname braced.
    pub surnames_braced: Vec<(String, String)>,
    /// Findings that are reported but not changed.
    pub notes: Notes,
}

#[derive(Default, Debug, Clone)]
pub(crate) struct Notes {
    pub undefined_macros: Vec<String>,
    pub conflicting_macros: Vec<String>,
    pub macro_cycles: Vec<String>,
    pub missing_crossrefs: Vec<(String, String)>,
    pub short_venues: Vec<(String, String, String)>,
    /// DOIs of possible duplicates that could not be looked up.
    pub dois_unchecked: Vec<String>,
    pub key_collisions: Vec<Vec<String>>,
}

impl FixReport {
    pub fn total_changes(&self) -> usize {
        self.parens_upgraded
            + self.pages_fixed
            + self.dois_fixed
            + self.urls_fixed
            + self.shortcuts_unbraced
            + self.junk_fields_removed
            + self.macros_resolved.len()
            + self.source.total_changes()
            + self.dedup.removed.len()
            + self.empty_fields_removed
            + self.crossrefs_moved.len()
            + usize::from(self.macros_reordered)
            + self.unicode.values_converted
            + self.titles.titles_changed
            + self.surnames_braced.len()
    }

    fn total_notes(&self) -> usize {
        let n = &self.notes;
        n.undefined_macros.len()
            + n.conflicting_macros.len()
            + n.macro_cycles.len()
            + n.missing_crossrefs.len()
            + n.short_venues.len()
            + usize::from(!n.dois_unchecked.is_empty())
            + n.key_collisions.len()
            + self.dedup.suspected.len()
            + self.source.duplicate_fields_conflicting.len()
            + self.unicode.unconverted.len()
            + self.unicode.math_problems.len()
            + usize::from(!self.titles.unchecked.is_empty())
            + usize::from(self.titles.cache_error.is_some())
    }

    /// The summary, one line per item, ready to print to either stream.
    pub fn summary_lines(&self, file: &str, junk_stripped: bool) -> Vec<String> {
        if self.total_changes() == 0 && self.total_notes() == 0 {
            return vec![format!("Checked '{file}': no issues found.")];
        }
        let verb = if self.total_changes() == 0 {
            "Checked"
        } else {
            "Repaired"
        };
        let mut out = vec![format!("{verb} '{file}':")];
        self.change_lines(&mut out, junk_stripped);
        let notes = self.note_lines();
        if !notes.is_empty() {
            out.push("Needs review (left unchanged):".to_string());
            out.extend(notes);
        }
        out
    }

    fn change_lines(&self, out: &mut Vec<String>, junk_stripped: bool) {
        let mut add = |n: usize, text: String| {
            if n > 0 {
                out.push(format!("  - {text}"));
            }
        };
        let s = &self.source;
        add(
            s.comments_hoisted,
            format!(
                "Moved {} comment line(s) from inside entries to above them",
                s.comments_hoisted
            ),
        );
        add(
            s.duplicate_fields_removed.len(),
            format!(
                "Removed {} repeated field(s) with identical values: {}",
                s.duplicate_fields_removed.len(),
                pairs(&s.duplicate_fields_removed)
            ),
        );
        add(
            s.stray_at_signs,
            format!(
                "Replaced {} stray '@' in comments with '(at)'",
                s.stray_at_signs
            ),
        );
        add(
            s.unwrapped_values.len(),
            format!(
                "Re-wrapped {} value(s) missing their outer braces: {}",
                s.unwrapped_values.len(),
                pairs(&s.unwrapped_values)
            ),
        );
        add(
            self.parens_upgraded,
            format!(
                "Upgraded {} legacy parenthesized entry delimiter(s) to '{{...}}'",
                self.parens_upgraded
            ),
        );
        add(
            self.pages_fixed,
            format!(
                "Standardized {} page range(s) to double hyphens ('--')",
                self.pages_fixed
            ),
        );
        add(
            self.dois_fixed,
            format!(
                "Normalized {} DOI(s) (stripped URL prefixes / unescaped underscores)",
                self.dois_fixed
            ),
        );
        add(
            self.urls_fixed,
            format!("Cleaned {} URL(s)", self.urls_fixed),
        );
        add(
            self.shortcuts_unbraced,
            format!(
                "Unbraced/canonicalized {} venue shortcut macro(s)",
                self.shortcuts_unbraced
            ),
        );
        add(
            self.macros_resolved.len(),
            format!(
                "Resolved and declared {} missing macro(s): {}",
                self.macros_resolved.len(),
                self.macros_resolved.join(", ")
            ),
        );
        add(
            usize::from(self.macros_reordered),
            "Reordered @string definitions so each follows the macros it uses".to_string(),
        );
        add(
            self.empty_fields_removed,
            format!("Removed {} empty field(s)", self.empty_fields_removed),
        );
        add(
            self.crossrefs_moved.len(),
            format!(
                "Moved {} crossref target(s) after the entries citing them: {}",
                self.crossrefs_moved.len(),
                self.crossrefs_moved.join(", ")
            ),
        );
        self.text_lines(out);
        self.merge_lines(out);
        if junk_stripped {
            out.push(format!(
                "  - Removed {} deprecated crawler metadata field(s)",
                self.junk_fields_removed
            ));
        }
    }

    /// Changes to text: Unicode, surnames, and capitals in titles.
    fn text_lines(&self, out: &mut Vec<String>) {
        let mut add = |n: usize, text: String| {
            if n > 0 {
                out.push(format!("  - {text}"));
            }
        };
        add(
            self.unicode.values_converted,
            format!(
                "Converted Unicode to LaTeX in {} value(s)",
                self.unicode.values_converted
            ),
        );
        let mut surnames: Vec<String> = self
            .surnames_braced
            .iter()
            .map(|(_, n)| n.clone())
            .collect();
        surnames.sort();
        surnames.dedup();
        add(
            self.surnames_braced.len(),
            format!(
                "Braced {} hyphenated surname(s) so BibTeX treats each as one name: {}",
                self.surnames_braced.len(),
                word_list(&surnames)
            ),
        );
        let t = &self.titles;
        add(
            t.titles_changed,
            format!(
                "Braced {} name(s) and acronym(s) in {} title(s) so styles keep their capitals: {}",
                t.protected.len(),
                t.titles_changed,
                word_list(&t.protected)
            ),
        );
    }

    /// The merged duplicates, with a hint to update `\cite` keys.
    fn merge_lines(&self, out: &mut Vec<String>) {
        let removed = &self.dedup.removed;
        if removed.is_empty() {
            return;
        }
        out.push(format!("  - Merged {} duplicate(s):", removed.len()));
        let only = DedupReport {
            removed: removed.clone(),
            suspected: Vec::new(),
        };
        out.extend(
            crate::dedup::summarize(&only)
                .into_iter()
                .map(|l| format!("      {l}")),
        );
        if removed.iter().any(|d| d.removed != d.kept) {
            out.push(
                "      Removed keys are kept as '% former-key:' lines; run \
                 'dider latex rekey --tex-only <file.tex>' to update \\cite commands"
                    .to_string(),
            );
        }
    }

    fn note_lines(&self) -> Vec<String> {
        let n = &self.notes;
        let mut out = Vec::new();
        let only = DedupReport {
            removed: Vec::new(),
            suspected: self.dedup.suspected.clone(),
        };
        out.extend(crate::dedup::summarize(&only));
        out.extend(self.source.duplicate_fields_conflicting.iter().map(|(k, f)| {
            format!("[{k}] repeated field '{f}' with a different value: kept the first, the other is a comment above the entry")
        }));
        out.extend(
            self.unicode
                .unconverted
                .iter()
                .map(|(at, chars)| format!("{at}: no LaTeX form for '{chars}', left as is")),
        );
        if !self.titles.unchecked.is_empty() {
            out.push(format!(
                "{} title word(s) not checked (Wiktionary unreachable), left as written; run again to check them: {}",
                self.titles.unchecked.len(),
                word_list(&self.titles.unchecked)
            ));
        }
        if let Some(e) = &self.titles.cache_error {
            out.push(format!("could not save the title-word cache: {e}"));
        }
        out.extend(
            self.unicode
                .math_problems
                .iter()
                .map(|(at, problem)| format!("{at}: {problem}; left as is")),
        );
        if !n.undefined_macros.is_empty() {
            out.push(format!(
                "undefined macro(s): {}",
                n.undefined_macros.join(", ")
            ));
        }
        if !n.conflicting_macros.is_empty() {
            out.push(format!(
                "@string defined more than once with different values (BibTeX uses the last): {}",
                n.conflicting_macros.join(", ")
            ));
        }
        if !n.macro_cycles.is_empty() {
            out.push(format!(
                "@string definitions that depend on each other in a cycle: {}",
                n.macro_cycles.join(", ")
            ));
        }
        if !n.dois_unchecked.is_empty() {
            out.push(format!(
                "{} DOI(s) of possible duplicates could not be looked up; those pairs were judged without them: {}",
                n.dois_unchecked.len(),
                word_list(&n.dois_unchecked)
            ));
        }
        out.extend(
            n.short_venues
                .iter()
                .map(|(k, f, v)| format!("[{k}] {f} '{v}' is too short to be a venue name")),
        );
        out.extend(
            n.missing_crossrefs
                .iter()
                .map(|(k, t)| format!("[{k}] crossref '{t}' is not in this file")),
        );
        out.extend(n.key_collisions.iter().map(|keys| {
            format!(
                "keys BibTeX treats as the same (case is ignored): {}",
                keys.join(", ")
            )
        }));
        out.into_iter().map(|l| format!("  - {l}")).collect()
    }
}

fn pairs(list: &[(String, String)]) -> String {
    list.iter()
        .map(|(k, f)| format!("[{k}] {f}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Up to 15 words, then a count of the rest.
fn word_list<'a>(words: impl IntoIterator<Item = &'a String>) -> String {
    let words: Vec<&String> = words.into_iter().collect();
    let shown: Vec<&str> = words.iter().take(15).map(|w| w.as_str()).collect();
    match words.len().saturating_sub(15) {
        0 => shown.join(", "),
        more => format!("{}, and {more} more", shown.join(", ")),
    }
}
