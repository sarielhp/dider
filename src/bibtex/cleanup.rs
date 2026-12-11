//! Whole-file structural cleanup on a parsed bibliography: orderings BibTeX
//! depends on, and problems that are reported rather than guessed at.

use crate::models::{BibDatabase, BibEntry, macro_identifiers_in};
use std::collections::{HashMap, HashSet};

/// Reorders `@string` definitions so each comes after every macro its value
/// uses (BibTeX reads them top to bottom). The order is otherwise kept.
/// Returns the names left in place because their dependencies form a cycle.
pub fn order_macros(db: &mut BibDatabase) -> Vec<String> {
    let defined: HashSet<String> = db
        .macros
        .iter()
        .map(|(k, _)| k.to_ascii_lowercase())
        .collect();
    let deps: Vec<Vec<String>> = db
        .macros
        .iter()
        .map(|(k, v)| {
            macro_identifiers_in(v)
                .into_iter()
                .map(|d| d.to_ascii_lowercase())
                .filter(|d| d != &k.to_ascii_lowercase() && defined.contains(d))
                .collect()
        })
        .collect();
    let mut pending: Vec<usize> = (0..db.macros.len()).collect();
    let mut emitted: HashSet<String> = HashSet::new();
    let mut order: Vec<usize> = Vec::with_capacity(pending.len());
    while !pending.is_empty() {
        let ready = pending
            .iter()
            .position(|&i| deps[i].iter().all(|d| emitted.contains(d)));
        let Some(pos) = ready else { break };
        let i = pending.remove(pos);
        emitted.insert(db.macros[i].0.to_ascii_lowercase());
        order.push(i);
    }
    let stuck: Vec<String> = pending.iter().map(|&i| db.macros[i].0.clone()).collect();
    order.extend(pending);
    let old = std::mem::take(&mut db.macros);
    let mut slots: Vec<Option<(String, String)>> = old.into_iter().map(Some).collect();
    db.macros = order.into_iter().filter_map(|i| slots[i].take()).collect();
    stuck
}

/// Macro names (BibTeX ignores case) defined more than once with different
/// values. BibTeX uses the last definition; nothing is changed.
pub fn conflicting_macros(db: &BibDatabase) -> Vec<String> {
    let mut values: HashMap<String, (String, HashSet<String>)> = HashMap::new();
    let mut order = Vec::new();
    for (k, v) in &db.macros {
        let lower = k.to_ascii_lowercase();
        let slot = values.entry(lower.clone()).or_insert_with(|| {
            order.push(lower);
            (k.clone(), HashSet::new())
        });
        slot.1.insert(crate::formatter::macro_value_literal(v));
    }
    order
        .into_iter()
        .filter_map(|k| {
            values
                .remove(&k)
                .filter(|(_, v)| v.len() > 1)
                .map(|(name, _)| name)
        })
        .collect()
}

/// Moves every entry named in another entry's `crossref` after the last
/// entry that refers to it, as BibTeX requires. Returns the moved keys.
pub fn order_crossrefs(db: &mut BibDatabase) -> Vec<String> {
    let mut last_referrer: HashMap<String, usize> = HashMap::new();
    for (i, e) in db.entries.iter().enumerate() {
        if let Some(target) = e.fields.get("crossref") {
            last_referrer.insert(target.trim().to_ascii_lowercase(), i);
        }
    }
    let late = |i: usize, key: &str| {
        last_referrer
            .get(&key.to_ascii_lowercase())
            .is_some_and(|&r| r > i)
    };
    let (moved, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut db.entries)
        .into_iter()
        .enumerate()
        .partition(|(i, e)| late(*i, &e.key));
    let keys = moved.iter().map(|(_, e)| e.key.clone()).collect();
    db.entries = kept.into_iter().chain(moved).map(|(_, e)| e).collect();
    keys
}

/// `(entry, field, value)` for each journal or booktitle with at most one
/// letter (`J`, `{X.}`): a placeholder or a cut-off value, not a venue.
pub fn short_venues(db: &BibDatabase) -> Vec<(String, String, String)> {
    let mut found = Vec::new();
    for entry in &db.entries {
        for field in ["journal", "journaltitle", "booktitle"] {
            let Some(value) = entry.fields.get(field) else {
                continue;
            };
            let letters = value.chars().filter(|c| c.is_alphabetic()).count();
            if letters <= 1 && !value.trim().is_empty() && !entry.is_macro_reference(field) {
                found.push((
                    entry.key.clone(),
                    field.to_string(),
                    value.trim().to_string(),
                ));
            }
        }
    }
    found
}

/// `(entry, target)` for each `crossref` naming an entry not in the file.
pub fn missing_crossrefs(db: &BibDatabase) -> Vec<(String, String)> {
    let keys: HashSet<String> = db
        .entries
        .iter()
        .map(|e| e.key.to_ascii_lowercase())
        .collect();
    db.entries
        .iter()
        .filter_map(|e| {
            let target = e.fields.get("crossref")?.trim();
            (!keys.contains(&target.to_ascii_lowercase()))
                .then(|| (e.key.clone(), target.to_string()))
        })
        .collect()
}

/// The entry named by `entry`'s `crossref` field, when it is in `db`
/// (BibTeX ignores case in keys). One level only: BibTeX does not chain
/// crossrefs, so the parent's own fields are what count.
pub fn crossref_parent<'a>(db: &'a BibDatabase, entry: &BibEntry) -> Option<&'a BibEntry> {
    let target = entry.fields.get("crossref")?.trim();
    db.entries
        .iter()
        .find(|e| e.key.eq_ignore_ascii_case(target))
}

fn field_present(entry: &BibEntry, name: &str) -> bool {
    entry.fields.get(name).is_some_and(|v| !v.trim().is_empty())
}

/// Whether `entry` has a non-empty `name`, counting fields inherited from
/// its `crossref` parent the way BibTeX does (see
/// `interchange::bridge`): same-name fields (year, date, editor, publisher,
/// booktitle, ...), plus the parent's `title` providing a citing entry's
/// `booktitle`. The parent's `title` never supplies the child's own
/// `title`. A missing parent inherits nothing.
pub fn has_field_or_inherited(db: &BibDatabase, entry: &BibEntry, name: &str) -> bool {
    if field_present(entry, name) {
        return true;
    }
    if name == "title" {
        return false;
    }
    let Some(parent) = crossref_parent(db, entry) else {
        return false;
    };
    (name == "booktitle" && field_present(parent, "title")) || field_present(parent, name)
}

/// Groups of keys BibTeX would treat as the same key (it ignores case), in
/// file order; each group has at least two entries.
pub fn key_collisions(db: &BibDatabase) -> Vec<Vec<String>> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for e in &db.entries {
        let lower = e.key.to_ascii_lowercase();
        match groups.iter_mut().find(|(k, _)| *k == lower) {
            Some((_, keys)) => keys.push(e.key.clone()),
            None => groups.push((lower, vec![e.key.clone()])),
        }
    }
    groups
        .into_iter()
        .map(|(_, keys)| keys)
        .filter(|keys| keys.len() > 1)
        .collect()
}

/// Byte spans of the words of `s` at brace depth 0, words being separated by
/// characters for which `sep` holds.
fn top_level_words(s: &str, sep: impl Fn(char) -> bool) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let (mut depth, mut start) = (0usize, None);
    for (i, c) in s.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && sep(c) {
            if let Some(st) = start.take() {
                spans.push((st, i));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(st) = start {
        spans.push((st, s.len()));
    }
    spans
}

/// `Har{-}Peled` (dblp's form) for a hyphenated surname written `Har-Peled`,
/// `{Har-Peled}` or `{Har{-}Peled}`; `None` when `word` has no hyphen or is
/// already in that form. Bracing only the hyphen keeps accents at the top
/// level, where BibTeX treats them as one letter: `{P{\'e}rez-Lantero}`
/// breaks alpha labels (`[{P{\'}}14]`), `P{\'e}rez{-}Lantero` gives `[Pér14]`.
fn braced_surname(word: &str) -> Option<String> {
    if word.contains("\\-") {
        return None;
    }
    let mut core = word;
    while is_one_group(core) && !core.contains(char::is_whitespace) {
        core = &core[1..core.len() - 1];
    }
    // A lowercase start (`{de-Silva}`) keeps its braces: without them BibTeX
    // reads the name as a "von" particle.
    let starts_upper =
        core.chars().next().is_some_and(char::is_uppercase) || core.starts_with("{\\");
    if !starts_upper || !(core.contains('-')) {
        return None;
    }
    let mut out = String::with_capacity(core.len() + 4);
    let mut depth = 0usize;
    for c in core.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if c == '-' && depth == 0 {
            out.push_str("{-}");
        } else {
            out.push(c);
        }
    }
    let ends_ok = !core.starts_with('-') && !core.ends_with('-');
    (ends_ok && out != word).then_some(out)
}

/// `word` is a single brace group: `{...}` whose first brace closes last.
fn is_one_group(word: &str) -> bool {
    if !word.starts_with('{') {
        return false;
    }
    let mut depth = 0usize;
    for (i, c) in word.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return i == word.len() - 1;
                }
            }
            _ => {}
        }
    }
    false
}

/// Byte spans of the surname words of one name: the words before the first
/// top-level comma ("Last, First"), or the last word ("First Last", where `~`
/// also separates words).
fn surname_spans(name: &str) -> Vec<(usize, usize)> {
    let words = top_level_words(name, |c| c.is_whitespace() || c == '~');
    let comma = words.iter().position(|&(a, b)| {
        top_level_words(&name[a..b], |c| c == ',').len() > 1 || name[a..b].ends_with(',')
    });
    match comma {
        Some(i) => words[..=i]
            .iter()
            .map(|&(a, b)| {
                let end = a + name[a..b].find(',').unwrap_or(b - a);
                (a, end)
            })
            .filter(|(a, b)| b > a)
            .collect(),
        None => words.last().copied().into_iter().collect(),
    }
}

/// Rewrites hyphenated surnames in an author or editor list as `Har{-}Peled`,
/// so BibTeX treats each as one name (alpha labels `[HR01]`, not `[HPR01]`).
/// First names keep their hyphen (`Jean-Pierre` abbreviates to `J.-P.`).
/// Returns the new value and the surnames changed.
pub fn brace_surnames(value: &str) -> (String, Vec<String>) {
    let words = top_level_words(value, char::is_whitespace);
    let mut names: Vec<(usize, usize)> = Vec::new();
    let mut start: Option<usize> = None;
    let mut end = 0;
    for &(a, b) in &words {
        if value[a..b].eq_ignore_ascii_case("and") {
            names.extend(start.take().map(|st| (st, end)));
        } else {
            start.get_or_insert(a);
            end = b;
        }
    }
    names.extend(start.map(|st| (st, end)));
    let mut edits = Vec::new();
    for (a, b) in names {
        for (sa, sb) in surname_spans(&value[a..b]) {
            if let Some(new) = braced_surname(&value[a + sa..a + sb]) {
                edits.push((a + sa, a + sb, new));
            }
        }
    }
    let mut out = value.to_string();
    let mut changed = Vec::new();
    for (a, b, new) in edits.into_iter().rev() {
        changed.push(new.clone());
        out.replace_range(a..b, &new);
    }
    changed.reverse();
    (out, changed)
}

/// Applies [`brace_surnames`] to every author and editor field; returns
/// `(entry key, surname)` for each change.
pub fn brace_compound_surnames(db: &mut BibDatabase) -> Vec<(String, String)> {
    let mut changes = Vec::new();
    for entry in db.entries.iter_mut() {
        for field in ["author", "editor"] {
            if entry.is_macro_reference(field) {
                continue;
            }
            let Some(value) = entry.fields.get(field) else {
                continue;
            };
            let (new, names) = brace_surnames(value);
            if !names.is_empty() {
                changes.extend(names.into_iter().map(|n| (entry.key.clone(), n)));
                // Removing a surname's outer braces can expose bare accents
                // (`{Garc\'ia-L\'opez}`); they get their own braces.
                let new = crate::unicode_latex::brace_accents(&new);
                entry.fields.insert(field.to_string(), new);
            }
        }
    }
    changes
}

/// Removes fields whose value is empty (`{}`, `""` or blank).
pub fn drop_empty_fields(db: &mut BibDatabase) -> usize {
    let mut removed = 0;
    for e in &mut db.entries {
        let before = e.fields.len();
        e.fields
            .retain(|_, v| !matches!(v.trim(), "" | "{}" | "\"\""));
        removed += before - e.fields.len();
    }
    removed
}

#[cfg(test)]
mod tests {
    #[test]
    fn hyphenated_surnames_are_braced_first_names_are_not() {
        let b = |s: &str| brace_surnames(s).0;
        assert_eq!(b("Sariel Har-Peled"), "Sariel Har{-}Peled");
        assert_eq!(
            b("S. {Har-Peled} and J.-P. Serre"),
            "S. Har{-}Peled and J.-P. Serre"
        );
        assert_eq!(b("S. {Har{-}Peled}"), "S. Har{-}Peled");
        assert_eq!(
            b("Har-Peled, Sariel and Jean-Pierre Serre"),
            "Har{-}Peled, Sariel and Jean-Pierre Serre"
        );
        assert_eq!(
            b("Pablo {P{\\'{e}}rez-Lantero}"),
            "Pablo P{\\'{e}}rez{-}Lantero"
        );
        assert_eq!(b("H. {{Gonz{\\'a}lez-Banos}}"), "H. Gonz{\\'a}lez{-}Banos");
        assert_eq!(
            b("J. Garc{\\'i}a-Lopez and P.~Ramos"),
            "J. Garc{\\'i}a{-}Lopez and P.~Ramos"
        );
        assert_eq!(
            b("Hans-Peter~Kriegel-Schmidt"),
            "Hans-Peter~Kriegel{-}Schmidt"
        );
        assert_eq!(
            b("Lévy-Leblond, J.-M. and Anand"),
            "Lévy{-}Leblond, J.-M. and Anand"
        );
        // Unchanged: dblp form, no hyphen, `\-` hints, lowercase starts,
        // groups with spaces.
        for s in [
            "S. Har{-}Peled",
            "Jean-Pierre Serre",
            "A. Ber\\-nard",
            "A. {de-Silva}",
            "{IEEE Computer-Society}",
            "Mary Brandeis",
        ] {
            assert_eq!(b(s), s, "{s}");
        }
        let mut db = BibDatabase::new();
        let mut e = BibEntry::new("g", "article");
        e.fields
            .insert("author".into(), "J. {Garc\\'ia-L\\'opez}".into());
        db.entries.push(e);
        brace_compound_surnames(&mut db);
        assert_eq!(
            db.entries[0].fields["author"],
            "J. Garc{\\'i}a{-}L{\\'o}pez"
        );
        assert!(brace_compound_surnames(&mut db).is_empty(), "idempotent");
        let once = b("Sariel Har-Peled and S. {Har-Peled}");
        assert_eq!(b(&once), once);
    }

    #[test]
    fn one_letter_venues_are_reported_not_taken_for_macros() {
        let mut db = BibDatabase::new();
        let mut e = BibEntry::new("a", "article");
        e.fields.insert("journal".into(), "J".into());
        db.entries.push(e);
        let mut real = BibEntry::new("b", "article");
        real.set_macro_field("journal", "J");
        db.entries.push(real);
        let mut ok = BibEntry::new("c", "inproceedings");
        ok.fields.insert("booktitle".into(), "SODA".into());
        db.entries.push(ok);
        assert_eq!(
            short_venues(&db),
            vec![("a".to_string(), "journal".to_string(), "J".to_string())]
        );
        // The bare reference `journal = J` is still an undefined macro.
        assert_eq!(db.undefined_macros(None), vec!["J", "SODA"]);
    }

    use super::*;
    use crate::models::BibEntry;

    fn macros(db: &BibDatabase) -> Vec<&str> {
        db.macros.iter().map(|(k, _)| k.as_str()).collect()
    }

    #[test]
    fn macros_follow_their_dependencies_and_keep_unused_ones() {
        let mut db = BibDatabase::new();
        for (k, v) in [
            ("SOCG91", "\"Proc. 7th \" # SOCG"),
            ("UNUSED", "{nobody}"),
            ("SOCG", "SOCGNAME"),
            ("SOCGNAME", "{Sympos. Comput. Geom.}"),
        ] {
            db.macros.push((k.to_string(), v.to_string()));
        }
        assert!(order_macros(&mut db).is_empty());
        assert_eq!(macros(&db), vec!["UNUSED", "SOCGNAME", "SOCG", "SOCG91"]);
    }

    #[test]
    fn macro_cycles_are_reported_and_left_in_place() {
        let mut db = BibDatabase::new();
        db.macros.push(("A".into(), "B # {x}".into()));
        db.macros.push(("B".into(), "A # {y}".into()));
        db.macros.push(("C".into(), "{c}".into()));
        assert_eq!(order_macros(&mut db), vec!["A", "B"]);
        assert_eq!(macros(&db), vec!["C", "A", "B"]);
    }

    #[test]
    fn conflicting_macro_definitions_are_found_case_insensitively() {
        let mut db = BibDatabase::new();
        db.macros
            .push(("IPL".into(), "{Inform. Process. Lett.}".into()));
        db.macros
            .push(("ipl".into(), "\"Information Processing Letters\"".into()));
        db.macros
            .push(("DCG".into(), "{Discrete Comput. Geom.}".into()));
        db.macros
            .push(("DCG".into(), "\"Discrete Comput. Geom.\"".into()));
        assert_eq!(conflicting_macros(&db), vec!["IPL"]);
    }

    #[test]
    fn macro_padding_is_a_conflict() {
        // Padding is part of a macro's value: macros are concatenated, so
        // `{Proc. }` and `{Proc.}` differ, and BibTeX would use the last
        // definition. Stored forms as the parser produces them (bare padded
        // text), plus fully braced/quoted manual forms.
        let mut db = BibDatabase::new();
        for (k, v) in [
            ("SOCG", "Proc. Annu. Sympos. Comput. Geom. "),
            ("socg", "Proc. Annu. Sympos. Comput. Geom."),
            ("X", " Foo "),
            ("X", "\"Foo\""),
            ("Y", "{ Foo }"),
            ("Y", "Foo"),
            // A delimiter-only difference still canonicalizes (via
            // `macro_value_literal`) and is not a conflict.
            ("DCG", "{Discrete Comput. Geom.}"),
            ("DCG", "\"Discrete Comput. Geom.\""),
        ] {
            db.macros.push((k.to_string(), v.to_string()));
        }
        assert_eq!(conflicting_macros(&db), vec!["SOCG", "X", "Y"]);

        // Padding inside a concatenation piece is likewise significant.
        let mut concat = BibDatabase::new();
        concat
            .macros
            .push(("prex".into(), "{Proc. } # SOCG".into()));
        concat.macros.push(("prex".into(), "{Proc.} # SOCG".into()));
        assert_eq!(conflicting_macros(&concat), vec!["prex"]);
        concat.macros[1] = ("prex".into(), "{Proc. } # SOCG".into());
        assert!(conflicting_macros(&concat).is_empty());
    }

    #[test]
    fn crossref_targets_move_after_their_referrers() {
        let mut db = BibDatabase::new();
        db.insert(BibEntry::new("proc", "proceedings"));
        db.insert(BibEntry::new("x", "article"));
        let mut a = BibEntry::new("a", "inproceedings");
        a.set_field("crossref", "Proc");
        db.insert(a);
        let mut b = BibEntry::new("b", "inproceedings");
        b.set_field("crossref", "nowhere");
        db.insert(b);
        assert_eq!(order_crossrefs(&mut db), vec!["proc"]);
        let keys: Vec<&str> = db.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys, vec!["x", "a", "b", "proc"]);
        assert!(order_crossrefs(&mut db).is_empty());
        assert_eq!(
            missing_crossrefs(&db),
            vec![("b".to_string(), "nowhere".to_string())]
        );
    }

    #[test]
    fn key_collisions_ignore_case() {
        let mut db = BibDatabase::new();
        for k in ["Smith20", "jones", "smith20", "SMITH20"] {
            db.insert(BibEntry::new(k, "misc"));
        }
        assert_eq!(
            key_collisions(&db),
            vec![vec!["Smith20", "smith20", "SMITH20"]]
        );
    }

    #[test]
    fn crossref_inherited_presence_follows_bibtex_mapping() {
        let mut db = BibDatabase::new();
        let mut child = BibEntry::new("paper", "inproceedings");
        child.set_field("crossref", "Proc");
        db.insert(child);
        let mut proc_entry = BibEntry::new("proc", "proceedings");
        proc_entry.set_field("title", "Proceedings of the Conference");
        proc_entry.set_field("year", "2020");
        db.insert(proc_entry);
        let child = &db.entries[0];
        // Case-insensitive parent lookup; the parent's title is the child's
        // booktitle, but never the child's title.
        assert_eq!(crossref_parent(&db, child).unwrap().key, "proc");
        assert!(has_field_or_inherited(&db, child, "booktitle"));
        assert!(has_field_or_inherited(&db, child, "year"));
        assert!(!has_field_or_inherited(&db, child, "title"));
        assert!(!has_field_or_inherited(&db, child, "publisher"));

        let mut orphan = BibEntry::new("orphan", "inproceedings");
        orphan.set_field("crossref", "nowhere");
        assert!(crossref_parent(&db, &orphan).is_none());
        assert!(!has_field_or_inherited(&db, &orphan, "booktitle"));
        assert!(!has_field_or_inherited(&db, &orphan, "year"));
    }

    #[test]
    fn empty_fields_are_dropped() {
        let mut db = BibDatabase::new();
        let mut e = BibEntry::new("k", "misc");
        e.set_field("note", "");
        e.set_field("url", " {} ");
        e.set_field("title", "T");
        db.insert(e);
        assert_eq!(drop_empty_fields(&mut db), 2);
        assert_eq!(db.entries[0].fields.len(), 1);
    }
}
