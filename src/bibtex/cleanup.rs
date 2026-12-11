//! Whole-file structural cleanup on a parsed bibliography: orderings BibTeX
//! depends on, and problems that are reported rather than guessed at.

use crate::models::{BibDatabase, BibEntry, macro_identifiers_in};
use std::collections::{HashMap, HashSet};

/// Case folding for citation keys: BibTeX ignores case, and dider keys may
/// be non-ASCII (`MÜLLER20` collides with `müller20`).
fn fold_key(s: &str) -> String {
    s.to_lowercase()
}

/// The empty forms `fix` drops: blank text, brace groups stored for
/// `{{}}` / `{{ }}`, quoted empties, and combinations such as `{}{}` or
/// `" "` — anything whose characters are only braces, quotes, whitespace
/// (including a zero-width space or BOM left before conversion) or an
/// escaped space has no content.
pub fn is_empty_value(value: &str) -> bool {
    value.chars().all(|c| {
        c.is_whitespace()
            || matches!(c, '{' | '}' | '"' | '\\')
            || matches!(c, '\u{200B}' | '\u{FEFF}')
    })
}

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
            last_referrer.insert(fold_key(target.trim()), i);
        }
    }
    let late = |i: usize, key: &str| last_referrer.get(&fold_key(key)).is_some_and(|&r| r > i);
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
            if letters <= 1 && !is_empty_value(value) && !entry.is_macro_reference(field) {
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
    let keys: HashSet<String> = db.entries.iter().map(|e| fold_key(&e.key)).collect();
    db.entries
        .iter()
        .filter_map(|e| {
            let target = e.fields.get("crossref")?.trim();
            (!keys.contains(&fold_key(target))).then(|| (e.key.clone(), target.to_string()))
        })
        .collect()
}

/// `(entry, target)` for each `xdata` target (an entry may list several,
/// comma-separated) naming an entry not in the file.
pub fn missing_xdata_targets(db: &BibDatabase) -> Vec<(String, String)> {
    let keys: HashSet<String> = db.entries.iter().map(|e| fold_key(&e.key)).collect();
    let mut found = Vec::new();
    for e in &db.entries {
        let Some(value) = e.fields.get("xdata") else {
            continue;
        };
        for part in value.split(',') {
            let target = part.trim();
            if !target.is_empty() && !keys.contains(&fold_key(target)) {
                found.push((e.key.clone(), target.to_string()));
            }
        }
    }
    found
}

/// The first entry whose key folds to `target` (BibTeX ignores case).
fn find_by_folded_key<'a>(db: &'a BibDatabase, target: &str) -> Option<&'a BibEntry> {
    let folded = fold_key(target.trim());
    db.entries.iter().find(|e| fold_key(&e.key) == folded)
}

/// The entry named by `entry`'s `crossref` field, when it is in `db`
/// (BibTeX ignores case in keys). One level only: BibTeX does not chain
/// crossrefs, so the parent's own fields are what count.
pub fn crossref_parent<'a>(db: &'a BibDatabase, entry: &BibEntry) -> Option<&'a BibEntry> {
    find_by_folded_key(db, entry.fields.get("crossref")?)
}

fn field_present(entry: &BibEntry, name: &str) -> bool {
    entry.fields.get(name).is_some_and(|v| !is_empty_value(v))
}

/// Every entry `entry` inherits fields from: its `crossref` parent, then
/// each entry named by `xdata` (biblatex inherits from both) that is in the
/// file. Absent targets contribute nothing.
fn collect_parents<'a>(
    entry: &BibEntry,
    find: impl Fn(&str) -> Option<&'a BibEntry>,
) -> Vec<&'a BibEntry> {
    let mut parents: Vec<&BibEntry> = Vec::new();
    let mut add = |target: &str| {
        if let Some(parent) = find(target)
            && !parents.iter().any(|p| std::ptr::eq(*p, parent))
        {
            parents.push(parent);
        }
    };
    if let Some(target) = entry.fields.get("crossref") {
        add(target);
    }
    if let Some(targets) = entry.fields.get("xdata") {
        for part in targets.split(',') {
            add(part);
        }
    }
    parents
}

/// The inheritance parents of `entry`, found by scanning `db`.
pub fn inheritance_parents<'a>(db: &'a BibDatabase, entry: &BibEntry) -> Vec<&'a BibEntry> {
    collect_parents(entry, |target| find_by_folded_key(db, target))
}

/// First entry per folded key: O(1) parent lookups for whole-file passes,
/// instead of a linear scan per entry and field.
pub fn parent_index(db: &BibDatabase) -> HashMap<String, &BibEntry> {
    let mut index = HashMap::new();
    for entry in &db.entries {
        index.entry(fold_key(&entry.key)).or_insert(entry);
    }
    index
}

/// The inheritance parents of `entry`, found through [`parent_index`].
pub fn inheritance_parents_from<'a>(
    index: &HashMap<String, &'a BibEntry>,
    entry: &BibEntry,
) -> Vec<&'a BibEntry> {
    collect_parents(entry, |target| index.get(&fold_key(target.trim())).copied())
}

/// Whether `entry` has a non-empty `name`, counting fields inherited from
/// `parents` the way BibTeX does (see `interchange::bridge`): same-name
/// fields (year, date, editor, publisher, booktitle, ...), plus a parent's
/// `title` providing a citing entry's `booktitle`. The parent's `title`
/// never supplies the child's own `title`.
pub fn has_field_or_inherited_from(entry: &BibEntry, parents: &[&BibEntry], name: &str) -> bool {
    if field_present(entry, name) {
        return true;
    }
    if name == "title" {
        return false;
    }
    parents.iter().any(|parent| {
        (name == "booktitle" && field_present(parent, "title")) || field_present(parent, name)
    })
}

/// Whether `entry` has a non-empty `name`, counting fields inherited from
/// its `crossref`/`xdata` parents in `db`. A missing parent inherits nothing.
pub fn has_field_or_inherited(db: &BibDatabase, entry: &BibEntry, name: &str) -> bool {
    has_field_or_inherited_from(entry, &inheritance_parents(db, entry), name)
}

/// Groups of keys BibTeX would treat as the same key (it ignores case), in
/// file order; each group has at least two entries.
pub fn key_collisions(db: &BibDatabase) -> Vec<Vec<String>> {
    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut group_of: HashMap<String, usize> = HashMap::new();
    for e in &db.entries {
        let folded = fold_key(&e.key);
        match group_of.get(&folded) {
            Some(&i) => groups[i].push(e.key.clone()),
            None => {
                group_of.insert(folded, groups.len());
                groups.push(vec![e.key.clone()]);
            }
        }
    }
    groups.into_iter().filter(|keys| keys.len() > 1).collect()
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

/// Dash characters that can separate the parts of a compound surname: the
/// ASCII hyphen plus the Unicode dashes and minus a copy-pasted name may
/// carry (conversion to LaTeX normally happens first, turning them into
/// `-`, `--` or `---`, which the run collapse in [`braced_surname`] then
/// treats as one separator).
fn is_surname_dash(c: char) -> bool {
    matches!(
        c,
        '-' | '\u{2010}'
            | '\u{2011}'
            | '\u{2012}'
            | '\u{2013}'
            | '\u{2014}'
            | '\u{2015}'
            | '\u{2212}'
    )
}

/// Initials such as `J.-P.` are a first name (or a lone initials token),
/// never a compound surname to brace.
fn is_initials_word(core: &str) -> bool {
    core.contains(is_surname_dash)
        && core.split(is_surname_dash).all(|part| {
            let part = part.strip_suffix('.').unwrap_or(part);
            part.chars().count() == 1 && part.chars().next().is_some_and(char::is_alphabetic)
        })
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
    if !starts_upper || !core.contains(is_surname_dash) || is_initials_word(core) {
        return None;
    }
    let mut out = String::with_capacity(core.len() + 4);
    let mut depth = 0usize;
    let mut chars = core.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if is_surname_dash(c) && depth == 0 {
            out.push_str("{-}");
            // A run of dashes (`--` from an en dash, `---` from an em dash)
            // is one separator, not two or three hyphens.
            while chars.peek().is_some_and(|&n| is_surname_dash(n)) {
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    let ends_ok = core.chars().next().is_some_and(|c| !is_surname_dash(c))
        && core
            .chars()
            .next_back()
            .is_some_and(|c| !is_surname_dash(c));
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
    // BibTeX also separates names by `and` joined with ties (`~and~`), so
    // ties separate words here exactly as they do in `surname_spans`.
    let words = top_level_words(value, |c| c.is_whitespace() || c == '~');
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
    for entry in &mut db.entries {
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
        e.fields.retain(|_, v| !is_empty_value(v));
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

#[cfg(test)]
#[path = "cleanup_bug_hunt_tests.rs"]
mod bug_hunt_tests;
