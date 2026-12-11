use std::collections::{BTreeSet, HashMap, HashSet};

const REFERENCE_FIELDS: &[&str] = &["crossref", "xref", "xdata", "related", "entryset"];

/// Fields whose literal values may be canonicalized into `@string` macro
/// references by the formatter (venues, months, publishers, and the like).
pub const MACRO_ELIGIBLE_FIELDS: &[&str] = &[
    "journal",
    "journaltitle",
    "booktitle",
    "month",
    "publisher",
    "institution",
    "organization",
    "series",
    "school",
];

#[derive(Clone, Debug, Default)]
pub struct BibEntry {
    pub key: String,
    pub entry_type: String,
    pub fields: HashMap<String, String>,
    pub former_keys: Vec<String>,
    /// Fields whose source value was a bare `@string` macro reference (or a
    /// `#` concatenation involving one), mapped to the raw unexpanded text.
    /// The marker is only honoured while `fields[name]` still equals that raw
    /// text, so later literal edits automatically invalidate it.
    pub macro_refs: HashMap<String, String>,
    /// `%` comment lines written directly above the entry (no blank line in
    /// between); they travel with the entry and are written back above it.
    pub leading_comments: Vec<String>,
}

/// Splits a raw BibTeX value on `#` and returns the parts that are bare
/// macro identifiers (neither braced, quoted, nor purely numeric).
pub fn macro_identifiers_in(value: &str) -> Vec<String> {
    let mut idents = Vec::new();
    for part in value.split('#') {
        let trimmed = part.trim();
        if trimmed.is_empty()
            || (trimmed.starts_with('{') && trimmed.ends_with('}'))
            || (trimmed.starts_with('"') && trimmed.ends_with('"'))
            || trimmed.chars().all(|c| c.is_ascii_digit())
        {
            continue;
        }
        let first = trimmed.chars().next().unwrap_or(' ');
        if (first.is_ascii_alphabetic() || first == '_')
            && trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ':')
        {
            idents.push(trimmed.to_string());
        }
    }
    idents
}

/// Case folding for citation keys: BibTeX ignores case, and dider keys may
/// be non-ASCII (`MÜLLER20` collides with `müller20`), matching
/// `cleanup::fold_key`.
fn fold_key(key: &str) -> String {
    key.trim().to_lowercase()
}

/// Strips one layer of wrapping braces or quotes (plus surrounding
/// whitespace) from a referenced key, in case a value reached the model
/// still delimited (`{parent}`, `"parent"`).
fn strip_key_delimiters(part: &str) -> &str {
    let mut stripped = part.trim();
    while stripped.len() >= 2
        && ((stripped.starts_with('{') && stripped.ends_with('}'))
            || (stripped.starts_with('"') && stripped.ends_with('"')))
    {
        stripped = stripped[1..stripped.len() - 1].trim();
    }
    stripped
}

/// Orders `@string` definitions so each comes after every (distinct) macro
/// its value uses, as BibTeX reads them top to bottom. Ties keep the
/// earliest definition first, matching `cleanup::order_macros`; names in a
/// dependency cycle stay in their original relative order at the end (the
/// linter reports those). A name repeated with several definitions is
/// "emitted" at its first definition, so a macro defined between two
/// redefinitions keeps the value it originally saw first.
pub(crate) fn order_macro_definitions(macros: &[(String, String)]) -> Vec<(String, String)> {
    let mut defined: HashSet<String> = HashSet::new();
    for (name, _) in macros {
        defined.insert(name.to_ascii_lowercase());
    }
    let mut dependents: HashMap<String, Vec<usize>> = HashMap::new();
    let mut remaining: Vec<usize> = Vec::with_capacity(macros.len());
    let mut ready: BTreeSet<usize> = BTreeSet::new();
    for (idx, (name, value)) in macros.iter().enumerate() {
        let own = name.to_ascii_lowercase();
        let mut deps: Vec<String> = Vec::new();
        for dep in macro_identifiers_in(value) {
            let dep = dep.to_ascii_lowercase();
            if dep != own && defined.contains(&dep) && !deps.contains(&dep) {
                deps.push(dep);
            }
        }
        if deps.is_empty() {
            ready.insert(idx);
        }
        remaining.push(deps.len());
        for dep in deps {
            dependents.entry(dep).or_default().push(idx);
        }
    }
    let mut emitted_names: HashSet<String> = HashSet::new();
    let mut emitted = vec![false; macros.len()];
    let mut order: Vec<usize> = Vec::with_capacity(macros.len());
    while let Some(&idx) = ready.iter().next() {
        ready.remove(&idx);
        emitted[idx] = true;
        order.push(idx);
        let name = macros[idx].0.to_ascii_lowercase();
        if emitted_names.insert(name.clone())
            && let Some(waiting) = dependents.get(&name)
        {
            for &waiting_idx in waiting {
                remaining[waiting_idx] -= 1;
                if remaining[waiting_idx] == 0 {
                    ready.insert(waiting_idx);
                }
            }
        }
    }
    for (idx, done) in emitted.iter().enumerate() {
        if !done {
            order.push(idx);
        }
    }
    order.into_iter().map(|idx| macros[idx].clone()).collect()
}

impl BibEntry {
    /// Sets a field whose value is a raw macro reference such as `DCG` or
    /// `LNCS # " 1234"`; the formatter emits it verbatim instead of bracing it.
    pub fn set_macro_field(&mut self, key: &str, raw: &str) {
        let name = key.trim().to_ascii_lowercase();
        self.fields.insert(name.clone(), raw.to_string());
        self.macro_refs.insert(name, raw.to_string());
    }

    /// True when the field's current value is exactly the macro reference text
    /// recorded at parse time (or via `set_macro_field`).
    pub fn is_macro_reference(&self, field: &str) -> bool {
        match (self.macro_refs.get(field), self.fields.get(field)) {
            (Some(raw), Some(val)) => raw == val,
            _ => false,
        }
    }

    pub fn referenced_keys(&self) -> Vec<String> {
        REFERENCE_FIELDS
            .iter()
            .filter_map(|field| self.fields.get(*field))
            .flat_map(|value| value.split(','))
            .map(strip_key_delimiters)
            .filter(|key| !key.is_empty())
            .map(str::to_owned)
            .collect()
    }

    pub fn rewrite_references(&mut self, mappings: &HashMap<String, String>) {
        for field in REFERENCE_FIELDS {
            if let Some(value) = self.fields.get_mut(*field) {
                *value = value
                    .split(',')
                    .map(|part| match mappings.get(part.trim()) {
                        Some(key) => {
                            let start = part.len() - part.trim_start().len();
                            let end = part.trim_end().len();
                            format!("{}{}{}", &part[..start], key, &part[end..])
                        }
                        None => part.to_owned(),
                    })
                    .collect::<Vec<_>>()
                    .join(",");
            }
        }
    }

    pub fn add_former_key(&mut self, key: &str) {
        let trimmed = key.trim();
        if !trimmed.is_empty() && !self.former_keys.iter().any(|k| k == trimmed) {
            self.former_keys.push(trimmed.to_string());
        }
    }

    pub fn new(key: &str, entry_type: &str) -> Self {
        Self {
            key: key.to_string(),
            entry_type: entry_type.to_string(),
            fields: HashMap::new(),
            former_keys: Vec::new(),
            macro_refs: HashMap::new(),
            leading_comments: Vec::new(),
        }
    }

    pub fn set_field(&mut self, key: &str, val: &str) {
        self.fields
            .insert(key.trim().to_ascii_lowercase(), val.to_string());
    }

    pub fn from_fields(key: &str, entry_type: &str, fields: HashMap<String, String>) -> Self {
        let normalized = fields
            .into_iter()
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v))
            .collect();
        Self {
            key: key.to_string(),
            entry_type: entry_type.to_string(),
            fields: normalized,
            former_keys: Vec::new(),
            macro_refs: HashMap::new(),
            leading_comments: Vec::new(),
        }
    }

    pub fn is_manually_verified(&self) -> bool {
        if let Some(audit) = self.fields.get("dider_audit") {
            let a = audit.to_ascii_uppercase();
            if a.contains("MANUAL") {
                return true;
            }
        }
        if let Some(v) = self.fields.get("dider_verified") {
            let v_lower = v.trim().to_ascii_lowercase();
            return v_lower == "manual" || v_lower == "true" || v_lower == "1";
        }
        false
    }

    pub fn is_explicitly_unverified(&self) -> bool {
        if self.key.starts_with("UNVERIFIED-") {
            return true;
        }
        if let Some(audit) = self.fields.get("dider_audit") {
            let a = audit.to_ascii_uppercase();
            if a.contains("UNVERIFIED") || a.contains("HALLUCINATION") {
                return true;
            }
        }
        self.fields.contains_key("doi_wrong")
    }

    /// Macro identifiers this entry references: every identifier in a field
    /// recorded as a macro reference at parse time, plus bare identifiers in
    /// macro-eligible fields (the only fields the formatter ever emits bare
    /// from a literal, via shortcut canonicalization).
    pub fn referenced_macros(&self) -> Vec<String> {
        let mut macros: Vec<String> = Vec::new();
        for (name, val) in &self.fields {
            let eligible = MACRO_ELIGIBLE_FIELDS
                .iter()
                .any(|f| name.eq_ignore_ascii_case(f));
            let real_ref = self.is_macro_reference(name);
            if !eligible && !real_ref {
                continue;
            }
            for ident in macro_identifiers_in(val) {
                // A one-letter braced value (`journal = {J}`) is a bad value,
                // not a shortcut; `cleanup::short_venues` reports it.
                if !real_ref && ident.chars().count() == 1 {
                    continue;
                }
                if !macros.iter().any(|m| m.eq_ignore_ascii_case(&ident)) {
                    macros.push(ident);
                }
            }
        }
        macros
    }

    pub fn referenced_macros_with_shortcuts(
        &self,
        shortcuts: Option<&crate::shortcut_registry::ShortcutRegistry>,
    ) -> Vec<String> {
        let mut macros = self.referenced_macros();
        if let Some(sc) = shortcuts {
            for (field, val) in &self.fields {
                if matches!(
                    field.to_ascii_lowercase().as_str(),
                    "journal" | "journaltitle" | "booktitle"
                ) && let Some(canonical) = sc.normalize_venue_field(val)
                    && !macros.iter().any(|m| m.eq_ignore_ascii_case(&canonical))
                {
                    macros.push(canonical);
                }
            }
        }
        macros
    }
}

/// Lookup by citation key as BibTeX resolves one: case-insensitively
/// (see [`BibDatabase::key_map`]), so `get`/`contains_key` fold the
/// probed key the same way the map was built.
#[derive(Debug, Default)]
pub struct KeyMap<'a> {
    by_key: HashMap<String, &'a BibEntry>,
}

impl<'a> KeyMap<'a> {
    pub fn get(&self, key: &str) -> Option<&&'a BibEntry> {
        self.by_key.get(&fold_key(key))
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.by_key.contains_key(&fold_key(key))
    }

    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct BibDatabase {
    pub entries: Vec<BibEntry>,
    pub macros: Vec<(String, String)>,
    pub preambles: Vec<String>,
    pub comments: Vec<String>,
}

impl BibDatabase {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            macros: Vec::new(),
            preambles: Vec::new(),
            comments: Vec::new(),
        }
    }
    pub fn iter(&self) -> std::slice::Iter<'_, BibEntry> {
        self.entries.iter()
    }
    pub fn insert(&mut self, entry: BibEntry) {
        self.entries.push(entry);
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn get(&self, key: &str) -> Option<&BibEntry> {
        self.entries.iter().find(|e| e.key == key)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut BibEntry> {
        self.entries.iter_mut().find(|e| e.key == key)
    }
    pub fn key_set(&self) -> std::collections::HashSet<&str> {
        self.entries.iter().map(|e| e.key.as_str()).collect()
    }
    /// Every entry by the keys BibTeX would resolve to it: its own key
    /// (case-insensitively folded, first entry wins where keys collide —
    /// BibTeX cites the first of duplicates), plus each of its former keys
    /// (`% former-key:` comments, and the `ids` aliases the parser folds
    /// into `former_keys`) where no real key or earlier former key already
    /// claims the folded name. Callers that need the canonical key read
    /// `entry.key` from the result.
    pub fn key_map(&self) -> KeyMap<'_> {
        let mut by_key: HashMap<String, &BibEntry> = HashMap::with_capacity(self.entries.len());
        for entry in &self.entries {
            by_key.entry(fold_key(&entry.key)).or_insert(entry);
        }
        for entry in &self.entries {
            for former in &entry.former_keys {
                by_key.entry(fold_key(former)).or_insert(entry);
            }
        }
        KeyMap { by_key }
    }

    pub fn undefined_macros(
        &self,
        shortcuts: Option<&crate::shortcut_registry::ShortcutRegistry>,
    ) -> Vec<String> {
        const STANDARD_MONTHS: &[&str] = &[
            "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
        ];
        let defined: std::collections::HashSet<String> = self
            .macros
            .iter()
            .map(|(k, _)| k.to_ascii_uppercase())
            .collect();

        let mut undefined = Vec::new();
        let mut seen = std::collections::HashSet::new();

        // References come from entry fields and from the values of macros
        // already defined here (e.g. `SOCG_1991 = SOCG # ", 1991"` needs
        // `SOCG`), so pulling one macro also pulls its dependencies.
        let from_entries = self
            .entries
            .iter()
            .flat_map(|e| e.referenced_macros_with_shortcuts(shortcuts));
        let from_macros = self
            .macros
            .iter()
            .flat_map(|(_, v)| macro_identifiers_in(v));
        for m in from_entries.chain(from_macros) {
            let upper = m.to_ascii_uppercase();
            if !defined.contains(&upper)
                && !STANDARD_MONTHS.contains(&upper.as_str())
                && seen.insert(upper)
            {
                undefined.push(m);
            }
        }
        undefined
    }

    /// Selects, from `candidates`, the macro definitions this database's
    /// entries and preambles actually need: every macro referenced by an
    /// entry field or a `@preamble` concatenation, plus, transitively,
    /// every macro referenced inside a selected macro's value. Duplicate
    /// definitions of a needed name are all kept, and the result is ordered
    /// so each definition comes after every macro it uses (see
    /// [`order_macro_definitions`]). Runs in time linear in the candidates
    /// plus the selected definitions' values: names index the candidates
    /// once instead of being rescanned per needed macro.
    pub fn required_macros(&self, candidates: &[(String, String)]) -> Vec<(String, String)> {
        let mut needed: HashSet<String> = self
            .entries
            .iter()
            .flat_map(|e| e.referenced_macros())
            .map(|m| m.to_ascii_uppercase())
            .collect();
        for preamble in &self.preambles {
            for ident in macro_identifiers_in(preamble) {
                needed.insert(ident.to_ascii_uppercase());
            }
        }
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, (name, _)) in candidates.iter().enumerate() {
            by_name
                .entry(name.to_ascii_uppercase())
                .or_default()
                .push(idx);
        }
        let mut pending: Vec<String> = needed.iter().cloned().collect();
        while let Some(name) = pending.pop() {
            let Some(indices) = by_name.get(&name) else {
                continue;
            };
            for &idx in indices {
                for dep in macro_identifiers_in(&candidates[idx].1) {
                    let upper = dep.to_ascii_uppercase();
                    if needed.insert(upper.clone()) {
                        pending.push(upper);
                    }
                }
            }
        }
        let selected: Vec<(String, String)> = candidates
            .iter()
            .filter(|(k, _)| needed.contains(&k.to_ascii_uppercase()))
            .cloned()
            .collect();
        order_macro_definitions(&selected)
    }

    pub fn resolve_macros_from_shortcuts(
        &mut self,
        shortcuts: &crate::shortcut_registry::ShortcutRegistry,
        fallback_bib: Option<&BibDatabase>,
    ) -> Vec<String> {
        let mut resolved = Vec::new();
        loop {
            let undefined = self.undefined_macros(Some(shortcuts));
            let mut added_this_pass = 0;
            for m in undefined {
                if let Some(canonical) = shortcuts.get_canonical_key(&m) {
                    if let Some(val) = shortcuts.registry.get(&canonical)
                        && !self
                            .macros
                            .iter()
                            .any(|(k, _)| k.eq_ignore_ascii_case(&canonical))
                    {
                        self.macros.push((canonical.clone(), val.clone()));
                        resolved.push(canonical);
                        added_this_pass += 1;
                    }
                } else if let Some(fb) = fallback_bib
                    && let Some((k, v)) = fb.macros.iter().find(|(k, _)| k.eq_ignore_ascii_case(&m))
                    && !self.macros.iter().any(|(mk, _)| mk.eq_ignore_ascii_case(k))
                {
                    self.macros.push((k.clone(), v.clone()));
                    resolved.push(k.clone());
                    added_this_pass += 1;
                }
            }
            if added_this_pass == 0 {
                break;
            }
        }
        resolved
    }

    pub fn sync_matching_preambles(
        &mut self,
        shortcuts: &crate::shortcut_registry::ShortcutRegistry,
    ) -> usize {
        let mut added = 0;
        let cmd_re =
            regex::Regex::new(r"\\(?:providecommand|newcommand|def)\s*\{\\?([a-zA-Z]+)\}").ok();
        for p in &shortcuts.preambles {
            let cmd = cmd_re
                .as_ref()
                .and_then(|r| r.captures(p))
                .and_then(|c| c.get(1))
                .map(|m| m.as_str());
            let needed = match cmd {
                Some(c) => {
                    let pattern = format!("\\{}", c);
                    self.macros.iter().any(|(_, v)| v.contains(&pattern))
                        || self
                            .entries
                            .iter()
                            .any(|e| e.fields.values().any(|v| v.contains(&pattern)))
                }
                None => false,
            };
            if needed
                && !self
                    .preambles
                    .iter()
                    .any(|existing| existing.trim() == p.trim())
            {
                self.preambles.push(p.clone());
                added += 1;
            }
        }
        added
    }
}

impl IntoIterator for BibDatabase {
    type Item = BibEntry;
    type IntoIter = std::vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bibdatabase_key_indexing() {
        let mut db = BibDatabase::new();
        db.insert(BibEntry::new("key_a", "article"));
        db.insert(BibEntry::new("key_b", "book"));

        let set = db.key_set();
        assert!(set.contains("key_a"));
        assert!(set.contains("key_b"));
        assert!(!set.contains("key_c"));

        let map = db.key_map();
        assert_eq!(map.get("key_a").unwrap().entry_type, "article");
        assert_eq!(map.get("key_b").unwrap().entry_type, "book");
        assert!(!map.contains_key("key_c"));
    }

    #[test]
    fn test_entry_macro_detection_and_resolution() {
        let mut entry = BibEntry::new("apt-79", "article");
        entry.set_field("journal", "IPL");
        entry.set_field("month", "jul");
        entry.set_field("year", "1979");

        let macros = entry.referenced_macros();
        assert!(macros.contains(&"IPL".to_string()));
        assert!(macros.contains(&"jul".to_string()));
        assert!(!macros.contains(&"1979".to_string()));

        let mut db = BibDatabase::new();
        db.insert(entry);

        let undefined = db.undefined_macros(None);
        assert_eq!(undefined, vec!["IPL"]);

        let mut shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        shortcuts.parse_content(r#"@string{IPL = "Inform. Process. Lett."}"#);

        let resolved = db.resolve_macros_from_shortcuts(&shortcuts, None);
        assert_eq!(resolved, vec!["IPL"]);
        assert_eq!(db.macros.len(), 1);
        assert_eq!(db.macros[0].0, "IPL");
        assert_eq!(db.macros[0].1, "Inform. Process. Lett.");

        assert!(db.undefined_macros(None).is_empty());
    }

    #[test]
    fn test_macro_reference_marker_tracks_current_value() {
        let mut entry = BibEntry::new("k", "article");
        entry.set_macro_field("journal", "DCG");
        assert!(entry.is_macro_reference("journal"));
        assert_eq!(entry.fields["journal"], "DCG");

        entry.set_field("journal", "Discrete Comput. Geom.");
        assert!(!entry.is_macro_reference("journal"));

        entry.set_field("title", "DCG");
        assert!(!entry.is_macro_reference("title"));
    }

    #[test]
    fn test_required_macros_is_transitive_and_keeps_order_and_duplicates() {
        let candidates: Vec<(String, String)> = [
            ("UNUSED", "{Nobody cites this}"),
            ("SOCG", "{Proc. Sympos. Comput. Geom.}"),
            ("SOCG_1991", "\"Proc. 7th \" # SOCG"),
            ("IPL", "{Inform. Process. Lett.}"),
            ("IPL", "\"Inform. Process. Lett.\""),
            ("dcg", "{Discrete Comput. Geom.}"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        let mut a = BibEntry::new("a", "inproceedings");
        a.set_macro_field("booktitle", "SOCG_1991");
        let mut b = BibEntry::new("b", "article");
        b.set_macro_field("journal", "ipl");
        b.set_macro_field("series", "DCG # \" 5\"");
        let mut db = BibDatabase::new();
        db.insert(a);
        db.insert(b);

        let required = db.required_macros(&candidates);
        let names: Vec<&str> = required.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, vec!["SOCG", "SOCG_1991", "IPL", "IPL", "dcg"]);

        let empty = BibDatabase::new();
        assert!(empty.required_macros(&candidates).is_empty());
    }

    #[test]
    fn test_padded_macro_values_resolve_by_name_and_keep_their_text() {
        // Healing is name-based: a padded stored value is preserved
        // verbatim, and an already-defined name is never re-added.
        let mut shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        shortcuts.parse_content(
            "@string{SOCG = {Proc. Annu. Sympos. Comput. Geom. }}\n\
             @string{IPL = {Inform. Process. Lett. }}\n",
        );
        let mut db = BibDatabase::new();
        db.macros.push((
            "socg".to_string(),
            "Proc. Annu. Sympos. Comput. Geom. ".to_string(),
        ));
        let mut entry = BibEntry::new("k", "article");
        entry.set_macro_field("booktitle", "SOCG");
        entry.set_macro_field("journal", "IPL");
        db.insert(entry);

        let resolved = db.resolve_macros_from_shortcuts(&shortcuts, None);
        assert_eq!(resolved, vec!["IPL"]);
        assert_eq!(db.macros.len(), 2, "{:?}", db.macros);
        assert_eq!(db.macros[1].1, "Inform. Process. Lett. ");
        assert!(db.undefined_macros(None).is_empty());

        // The main-bib fallback likewise matches by name only.
        let mut fallback = BibDatabase::new();
        fallback
            .macros
            .push(("CACM".to_string(), "Commun. ACM ".to_string()));
        let mut db2 = BibDatabase::new();
        let mut e2 = BibEntry::new("k2", "article");
        e2.set_macro_field("journal", "CACM");
        db2.insert(e2);
        let resolved = db2.resolve_macros_from_shortcuts(&shortcuts, Some(&fallback));
        assert_eq!(resolved, vec!["CACM"]);
        assert_eq!(db2.macros, fallback.macros);

        // Required-macro selection is by name; padded candidates pass
        // through unchanged.
        let candidates = vec![
            (
                "SOCG".to_string(),
                "Proc. Annu. Sympos. Comput. Geom. ".to_string(),
            ),
            ("UNUSED".to_string(), "Nobody uses this".to_string()),
        ];
        assert_eq!(db.required_macros(&candidates), candidates[..1]);
    }

    #[test]
    fn test_resolve_macros_pulls_dependencies_of_resolved_macros() {
        let mut shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        shortcuts.parse_content(
            "@string{SOCG = \"Proc. Sympos. Comput. Geom.\"}\n@string{SOCG_1991 = SOCG # \", 1991\"}\n",
        );
        let mut entry = BibEntry::new("s2", "inproceedings");
        entry.set_macro_field("booktitle", "SOCG_1991");
        let mut db = BibDatabase::new();
        db.insert(entry);

        let mut resolved = db.resolve_macros_from_shortcuts(&shortcuts, None);
        resolved.sort();
        assert_eq!(resolved, vec!["SOCG", "SOCG_1991"]);
        assert!(db.undefined_macros(None).is_empty());
    }
}

#[cfg(test)]
#[path = "models_bug_hunt_tests.rs"]
mod bug_hunt_tests;
