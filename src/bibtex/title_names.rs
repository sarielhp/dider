//! Decides whether a capitalized title word is a name (Lipschitz, Berlin)
//! that must stay capitalized, and protects such words in titles.
//!
//! Each word is asked about at most once. The answer comes from, in order:
//! 1. the cache file `title_names.tsv` in dider's config directory, which is
//!    seeded with every single word the user's bibliographies already brace
//!    (`{Voronoi}`) and can be edited by hand;
//! 2. the system word list (`/usr/share/dict/words`), which lists names
//!    capitalized: a word found only capitalized is a name, a word found in
//!    lowercase is not;
//! 3. Wiktionary, whose page titles are case-sensitive: a word with a
//!    capitalized page and no lowercase page is a name. Both answers are
//!    cached. A word on neither page is most likely a rare name.
//!
//! Words both common and names (Green, Fisher) cannot be told apart this way;
//! in a Title Case title they are left as written.

use crate::models::BibDatabase;
use crate::title_case::{self, title_words};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;
use unicode_normalization::UnicodeNormalization;

pub const CACHE_FILE: &str = "title_names.tsv";
const WORD_LIST: &str = "/usr/share/dict/words";
const WIKTIONARY_API: &str = "https://en.wiktionary.org/w/api.php";
/// Two page titles per word; the API takes at most 50 per request.
const WORDS_PER_REQUEST: usize = 25;
const HEADER: &str = "\
# dider: capitalized words found in titles. Format: WORD<TAB>name|common<TAB>source\n\
# 'name' keeps the word capitalized (dider adds braces in titles); 'common' lets\n\
# bibliography styles lowercase it. Edit freely. Words braced in a bibliography\n\
# are marked 'name' (source 'braced').\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Name,
    Common,
}

impl Verdict {
    fn as_str(self) -> &'static str {
        match self {
            Verdict::Name => "name",
            Verdict::Common => "common",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        // Hand edits are forgiving about the verdict's case.
        let s = s.trim();
        if s.eq_ignore_ascii_case("name") {
            Some(Verdict::Name)
        } else if s.eq_ignore_ascii_case("common") {
            Some(Verdict::Common)
        } else {
            None
        }
    }
}

/// Cache keys are NFC-normalized so a hand-typed decomposed word
/// (`E` + combining acute) matches the composed word titles produce.
fn normalize_word(word: &str) -> String {
    word.nfc().collect()
}

/// The word -> verdict file.
#[derive(Debug, Default)]
pub struct NameCache {
    path: Option<PathBuf>,
    entries: BTreeMap<String, (Verdict, String)>,
    /// Words changed by `set` since loading; `save` merges only these into
    /// the file as it then stands (see `save`).
    changed: BTreeSet<String>,
    dirty: bool,
}

impl NameCache {
    pub fn load() -> Self {
        Self::load_from(crate::config::Config::config_dir().join(CACHE_FILE))
    }

    /// Reads `path`; a missing or unreadable file gives an empty cache.
    pub fn load_from(path: PathBuf) -> Self {
        // Lossy: an invalid UTF-8 sequence drops only its own line (the
        // replacement character marks it below), never the whole file.
        let text = std::fs::read(&path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let mut entries = BTreeMap::new();
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            if line.contains('\u{fffd}') {
                continue;
            }
            let mut parts = line.split('\t');
            let (Some(word), Some(verdict)) = (parts.next(), parts.next()) else {
                continue;
            };
            let word = normalize_word(word.trim());
            if word.is_empty() || word.contains(char::is_whitespace) {
                continue;
            }
            if let Some(v) = Verdict::parse(verdict) {
                let source = parts.next().unwrap_or("").trim().to_string();
                entries.insert(word, (v, source));
            }
        }
        NameCache {
            path: Some(path),
            entries,
            changed: BTreeSet::new(),
            dirty: false,
        }
    }

    pub fn get(&self, word: &str) -> Option<Verdict> {
        self.entries.get(&normalize_word(word)).map(|(v, _)| *v)
    }

    pub fn set(&mut self, word: &str, verdict: Verdict, source: &str) {
        if self.get(word) != Some(verdict) {
            let word = normalize_word(word);
            self.entries
                .insert(word.clone(), (verdict, source.to_string()));
            self.changed.insert(word);
            self.dirty = true;
        }
    }

    /// Writes the file if anything changed.
    pub fn save(&self) -> anyhow::Result<()> {
        use std::fmt::Write as _;
        let Some(path) = self.path.as_ref().filter(|_| self.dirty) else {
            return Ok(());
        };
        // Serialize with other writers, then merge only this process's
        // changed words into the file as it now stands: a concurrent
        // writer (or a hand edit made while lookups ran) must not lose
        // the words it saved, nor have its hand edits to untouched words
        // overwritten by this process's older snapshot.
        let _lock = crate::fs_utils::lock_file_exclusive(path)?;
        let mut entries = Self::load_from(path.clone()).entries;
        for word in &self.changed {
            if let Some(entry) = self.entries.get(word) {
                entries.insert(word.clone(), entry.clone());
            }
        }
        let mut text = HEADER.to_string();
        for (word, (verdict, source)) in &entries {
            let _ = writeln!(text, "{word}\t{}\t{source}", verdict.as_str());
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        crate::fs_utils::replace_atomically(path, text.as_bytes())
    }
}

static SYSTEM_WORDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    if cfg!(test) {
        return HashSet::new();
    }
    std::fs::read_to_string(WORD_LIST)
        .map(|t| t.lines().map(str::to_string).collect())
        .unwrap_or_default()
});

/// What a word list says about a capitalized `word`, if anything.
pub fn word_list_verdict(list: &HashSet<String>, word: &str) -> Option<Verdict> {
    if list.contains(&word.to_lowercase()) {
        Some(Verdict::Common)
    } else if list.contains(word) {
        Some(Verdict::Name)
    } else {
        None
    }
}

/// What the cache or the word list says about `word`, without asking
/// Wiktionary.
pub fn known_verdict(cache: &NameCache, word: &str) -> Option<Verdict> {
    cache
        .get(word)
        .or_else(|| word_list_verdict(&SYSTEM_WORDS, word))
}

/// Single capitalized words the user braced in a title (`{Voronoi}`,
/// `{Erd{\H{o}}s}`); braces around several words are ignored.
pub fn braced_words(title: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    let mut escaped = false;
    for (i, c) in title.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '{' => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    found.extend(single_word_group(&title[start + 1..i]));
                }
            }
            _ => {}
        }
    }
    found
}

/// The inside of `s` when one brace pair wraps the whole string
/// (`{Voronoi}` -> `Voronoi`); `None` otherwise.
fn outer_braced(s: &str) -> Option<&str> {
    if !s.starts_with('{') || !s.ends_with('}') {
        return None;
    }
    let (mut depth, mut escaped) = (0usize, false);
    for (i, c) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return (i == s.len() - 1).then_some(&s[1..i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn single_word_group(inner: &str) -> Vec<String> {
    let mut inner = inner.trim();
    while let Some(stripped) = outer_braced(inner) {
        inner = stripped.trim();
    }
    if inner.contains(char::is_whitespace) {
        return Vec::new();
    }
    title_words(inner)
        .into_iter()
        .filter(|w| w.capitalized())
        .filter_map(|w| w.text)
        .collect()
}

fn titles(db: &BibDatabase) -> impl Iterator<Item = &String> {
    db.entries.iter().filter_map(|e| e.fields.get("title"))
}

/// Marks the words braced in `db` or `main` as names, except ordinary words.
pub fn seed(cache: &mut NameCache, db: &BibDatabase, main: Option<&BibDatabase>) {
    for title in titles(db).chain(main.into_iter().flat_map(titles)) {
        // A braced ordinary word (`{Introduction}`) is not evidence of a name;
        // the word list knows those.
        for word in braced_words(title) {
            // Words already known as names need no entry.
            if known_verdict(cache, &word).is_none() {
                cache.set(&word, Verdict::Name, "braced");
            }
        }
    }
}

/// Title words whose verdict is not known yet.
pub fn missing_words(db: &BibDatabase, cache: &NameCache) -> Vec<String> {
    let set: BTreeSet<String> = titles(db)
        .flat_map(|t| title_case::words_needing_verdict(t))
        .filter(|w| known_verdict(cache, w).is_none())
        .collect();
    set.into_iter().collect()
}

/// Verdicts from one Wiktionary `action=query` response for `words`.
pub fn verdicts_from_response(
    json: &serde_json::Value,
    words: &[String],
) -> HashMap<String, Verdict> {
    let query = &json["query"];
    // A response without `pages` says nothing about any word: yield no
    // verdicts (the caller leaves them unchecked) instead of treating
    // every word as a name that is on neither page.
    if !query["pages"].is_object() {
        return HashMap::new();
    }
    let renamed: HashMap<&str, &str> = query["normalized"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| Some((n["from"].as_str()?, n["to"].as_str()?)))
        .collect();
    let existing: HashSet<&str> = query["pages"]
        .as_object()
        .into_iter()
        .flat_map(|pages| pages.values())
        .filter(|p| p.get("missing").is_none())
        .filter_map(|p| p["title"].as_str())
        .collect();
    let exists = |t: &str| existing.contains(renamed.get(t).copied().unwrap_or(t));
    words
        .iter()
        .map(|w| {
            // A lowercase page means an ordinary word; otherwise a name
            // (capitalized page only, or a rare word on neither page).
            let verdict = if exists(&w.to_lowercase()) {
                Verdict::Common
            } else {
                Verdict::Name
            };
            (w.clone(), verdict)
        })
        .collect()
}

/// Asks Wiktionary about `words`. Returns the verdicts found and the words
/// that could not be checked (network or server trouble stops the lookups).
pub async fn wiktionary_verdicts(words: &[String]) -> (HashMap<String, Verdict>, Vec<String>) {
    if !crate::transport::current_policy().can_request_online() {
        return (HashMap::new(), words.to_vec());
    }
    let client = crate::transport::Transport::build_client(Duration::from_secs(10));
    let mut found = HashMap::new();
    for (n, chunk) in words.chunks(WORDS_PER_REQUEST).enumerate() {
        let titles: Vec<String> = chunk
            .iter()
            .flat_map(|w| [w.clone(), w.to_lowercase()])
            .collect();
        let url = reqwest::Url::parse_with_params(
            WIKTIONARY_API,
            &[
                ("action", "query"),
                ("format", "json"),
                ("titles", titles.join("|").as_str()),
            ],
        );
        let response = match url {
            Ok(url) => client.get(url).send().await.ok(),
            Err(_) => None,
        };
        let json = match response {
            Some(r) if r.status().is_success() => r.json::<serde_json::Value>().await.ok(),
            _ => None,
        };
        let Some(json) = json.filter(|j| j["query"].is_object() && j["query"]["pages"].is_object())
        else {
            return (found, words[n * WORDS_PER_REQUEST..].to_vec());
        };
        found.extend(verdicts_from_response(&json, chunk));
    }
    (found, Vec::new())
}

/// What protecting titles did.
#[derive(Default, Debug, Clone)]
pub struct TitleReport {
    pub titles_changed: usize,
    /// Words that got braces.
    pub protected: BTreeSet<String>,
    /// Unknown words braced because a sentence-case title capitalizes them.
    pub learned: BTreeSet<String>,
    /// Words that could not be looked up; left as written.
    pub unchecked: Vec<String>,
    pub cache_error: Option<String>,
}

/// Braces the names and acronyms in every title, using what `cache` and the
/// word list know; unknown words are left as written.
pub fn apply(db: &mut BibDatabase, cache: &NameCache) -> TitleReport {
    let mut report = TitleReport::default();
    let is_name = |w: &str| known_verdict(cache, w).map(|v| v == Verdict::Name);
    for entry in &mut db.entries {
        let Some(title) = entry.fields.get("title") else {
            continue;
        };
        if entry.macro_refs.get("title") == Some(title) {
            continue;
        }
        let (new, words) = title_case::protect_title(title, &is_name);
        if new != *title {
            entry.fields.insert("title".to_string(), new);
            report.titles_changed += 1;
            report.learned.extend(
                words
                    .iter()
                    .filter(|w| known_verdict(cache, w).is_none())
                    .cloned(),
            );
            report.protected.extend(words);
        }
    }
    report
}

/// Seeds the cache, looks up new words on Wiktionary (never in tests), and
/// protects the titles of `db`.
pub async fn protect_titles(db: &mut BibDatabase, main: Option<&BibDatabase>) -> TitleReport {
    let mut cache = NameCache::load();
    seed(&mut cache, db, main);
    let missing = missing_words(db, &cache);
    let unchecked = if missing.is_empty() || cfg!(test) {
        missing
    } else {
        let (found, rest) = wiktionary_verdicts(&missing).await;
        for (word, verdict) in found {
            cache.set(&word, verdict, "wiktionary");
        }
        rest
    };
    let mut report = apply(db, &cache);
    for word in &report.learned {
        cache.set(word, Verdict::Name, "sentence case");
    }
    report.unchecked = unchecked;
    report.cache_error = cache.save().err().map(|e| e.to_string());
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::BibEntry;

    fn db_with_titles(titles: &[&str]) -> BibDatabase {
        let mut db = BibDatabase::new();
        for (n, t) in titles.iter().enumerate() {
            let mut e = BibEntry::new(&format!("k{n}"), "article");
            e.fields.insert("title".into(), (*t).into());
            db.entries.push(e);
        }
        db
    }

    #[test]
    fn braced_single_words_seed_the_cache() {
        assert_eq!(
            braced_words(
                "On {Voronoi} and {Erd{\\H{o}}s}, {Fr\\'echet}, {NP}, {Two Words}, {\\'e}"
            ),
            vec!["Voronoi", "Erdős", "Fréchet"]
        );
        assert!(braced_words("{On Voronoi Diagrams}").is_empty());
    }

    #[test]
    fn word_list_says_name_only_for_capital_only_entries() {
        let list: HashSet<String> = ["Euclidean", "Fisher", "fisher", "graph"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(word_list_verdict(&list, "Euclidean"), Some(Verdict::Name));
        assert_eq!(word_list_verdict(&list, "Fisher"), Some(Verdict::Common));
        assert_eq!(word_list_verdict(&list, "Graph"), Some(Verdict::Common));
        assert_eq!(word_list_verdict(&list, "Lipschitz"), None);
    }

    #[test]
    fn wiktionary_response_is_read_case_sensitively() {
        let json = serde_json::json!({"query": {
            "normalized": [{"from": "Fre\u{301}chet", "to": "Fréchet"}],
            "pages": {
                "1": {"title": "Lipschitz"},
                "-1": {"title": "lipschitz", "missing": ""},
                "2": {"title": "Graph"}, "3": {"title": "graph"},
                "-2": {"title": "Kirkpatrick", "missing": ""},
                "-3": {"title": "kirkpatrick", "missing": ""},
                "4": {"title": "Fréchet"},
            }
        }});
        let words: Vec<String> = ["Lipschitz", "Graph", "Kirkpatrick", "Fre\u{301}chet"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let v = verdicts_from_response(&json, &words);
        assert_eq!(v["Lipschitz"], Verdict::Name);
        assert_eq!(v["Graph"], Verdict::Common);
        assert_eq!(
            v["Kirkpatrick"],
            Verdict::Name,
            "on neither page: a rare name"
        );
        assert_eq!(v["Fre\u{301}chet"], Verdict::Name);
    }

    #[test]
    fn cache_round_trips_and_user_edits_win() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CACHE_FILE);
        let mut cache = NameCache::load_from(path.clone());
        cache.set("Voronoi", Verdict::Name, "wiktionary");
        cache.set("Graph", Verdict::Common, "wiktionary");
        cache.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# dider"));
        assert!(text.contains("Voronoi\tname\twiktionary\n"));
        // The user flips a verdict by hand; dider keeps it.
        std::fs::write(&path, text.replace("Graph\tcommon", "Graph\tname")).unwrap();
        let cache = NameCache::load_from(path);
        assert_eq!(cache.get("Graph"), Some(Verdict::Name));
    }

    #[test]
    fn titles_are_protected_from_seeded_and_cached_verdicts() {
        let mut db = db_with_titles(&[
            "Kinetic {Voronoi} Diagrams",
            "Approximating Voronoi Diagrams of Lipschitz Maps",
            "On the Hausdorff distance between point sets",
        ]);
        let mut cache = NameCache::default();
        seed(&mut cache, &db, None);
        assert_eq!(
            missing_words(&db, &cache),
            vec!["Diagrams", "Lipschitz", "Maps"]
        );
        cache.set("Lipschitz", Verdict::Name, "wiktionary");
        cache.set("Diagrams", Verdict::Common, "wiktionary");
        let report = apply(&mut db, &cache);
        assert_eq!(
            db.entries[1].fields["title"],
            "Approximating {Voronoi} Diagrams of {Lipschitz} Maps"
        );
        assert_eq!(
            db.entries[2].fields["title"],
            "On the {Hausdorff} distance between point sets"
        );
        assert_eq!(report.titles_changed, 2);
        assert_eq!(
            report.learned.iter().collect::<Vec<_>>(),
            vec!["Hausdorff"],
            "unknown but capitalized in a sentence-case title"
        );
        let again = apply(&mut db, &cache);
        assert_eq!(again.titles_changed, 0, "idempotent");
    }

    #[test]
    fn braced_words_include_double_braces_and_accent_led_words() {
        assert_eq!(
            braced_words("On {{Voronoi}} and {Lipschitz } and {\\'Ecole} and {\\v{S}imek} Maps"),
            vec!["Voronoi", "Lipschitz", "École", "Šimek"]
        );
        assert!(
            braced_words("On {\\'e} Maps").is_empty(),
            "a lone accent letter is not a word"
        );
        assert!(
            braced_words("{On Voronoi Diagrams}").is_empty(),
            "braces around several words are still ignored"
        );
    }

    #[test]
    fn cache_load_tolerates_malformed_crlf_duplicate_and_unicode_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CACHE_FILE);
        std::fs::write(
            &path,
            "Voronoi\tname\tbraced\r\nGraph\tcommon\twiktionary\r\n\
             badline-without-tab\n\tname\tx\nFoo Bar\tname\tx\n\
             Dup\tname\ta\nDup\tcommon\tb\n  Spaced  \t NAME \t src \n\
             NoSource\tcommon\nDecompE\u{301}\tname\tx\n\
             # a comment\n   # an indented comment\n\n",
        )
        .unwrap();
        let mut cache = NameCache::load_from(path.clone());
        assert_eq!(cache.get("Voronoi"), Some(Verdict::Name), "CRLF line");
        assert_eq!(cache.get("Graph"), Some(Verdict::Common), "CRLF line");
        assert_eq!(
            cache.get("Dup"),
            Some(Verdict::Common),
            "the later duplicate line wins"
        );
        assert_eq!(cache.get("Spaced"), Some(Verdict::Name));
        assert_eq!(cache.get("NoSource"), Some(Verdict::Common));
        assert_eq!(
            cache.get("DecompÉ"),
            Some(Verdict::Name),
            "a decomposed key matches the composed word"
        );
        assert_eq!(cache.get("DecompE\u{301}"), Some(Verdict::Name));
        assert_eq!(cache.get(""), None, "empty words are malformed");
        assert_eq!(cache.get("Foo Bar"), None, "words contain no spaces");
        assert_eq!(cache.get("badline-without-tab"), None);

        cache.set("Cafe\u{301}", Verdict::Name, "src");
        assert_eq!(cache.get("Café"), Some(Verdict::Name));
        cache.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Caf\u{e9}\tname\tsrc\n"), "{text}");
        assert!(!text.contains("Cafe\u{301}\t"), "{text}");
        assert!(text.contains("Voronoi\tname\tbraced\n"), "{text}");
    }

    #[test]
    fn cache_load_survives_invalid_utf8_without_losing_other_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CACHE_FILE);
        std::fs::write(
            &path,
            b"Voronoi\tname\tx\nBad\xffWord\tname\ty\nGraph\tcommon\tz\n",
        )
        .unwrap();
        let mut cache = NameCache::load_from(path.clone());
        assert_eq!(cache.get("Voronoi"), Some(Verdict::Name));
        assert_eq!(cache.get("Graph"), Some(Verdict::Common));
        assert_eq!(cache.get("Bad\u{fffd}Word"), None);
        cache.set("Delta", Verdict::Name, "test");
        cache.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Voronoi\tname\tx\n"), "{text}");
        assert!(text.contains("Delta\tname\ttest\n"), "{text}");
        assert!(!text.contains('\u{fffd}'), "{text}");
    }

    #[test]
    fn concurrent_cache_writers_merge_instead_of_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CACHE_FILE);
        std::fs::write(&path, "Graph\tcommon\twiktionary\n").unwrap();
        let mut a = NameCache::load_from(path.clone());
        let mut b = NameCache::load_from(path.clone());
        a.set("Alpha", Verdict::Name, "a");
        b.set("Beta", Verdict::Common, "b");
        // A hand edit lands while both processes are still running.
        std::fs::write(&path, "Graph\tname\thand\nUserWord\tname\thand\n").unwrap();
        a.save().unwrap();
        b.save().unwrap();
        let after = NameCache::load_from(path);
        assert_eq!(
            after.get("Alpha"),
            Some(Verdict::Name),
            "a's word survives b's save"
        );
        assert_eq!(after.get("Beta"), Some(Verdict::Common));
        assert_eq!(
            after.get("Graph"),
            Some(Verdict::Name),
            "the hand edit to an untouched word survives both saves"
        );
        assert_eq!(after.get("UserWord"), Some(Verdict::Name));
    }

    #[test]
    fn wiktionary_lowercase_page_only_is_common_and_missing_pages_is_unchecked() {
        let json = serde_json::json!({"query": {"pages": {
            "1": {"title": "orbit"},
            "-1": {"title": "Orbit", "missing": ""},
        }}});
        let words = vec!["Orbit".to_string(), "Zephyr".to_string()];
        let v = verdicts_from_response(&json, &words);
        assert_eq!(v["Orbit"], Verdict::Common);
        assert_eq!(v["Zephyr"], Verdict::Name, "on neither page: a rare name");

        // No `pages`: no verdicts at all, so the caller leaves the words
        // unchecked instead of caching them as names.
        let bare = serde_json::json!({"query": {"normalized": []}});
        assert!(verdicts_from_response(&bare, &words).is_empty());
        assert!(verdicts_from_response(&serde_json::json!({}), &words).is_empty());
    }

    #[tokio::test]
    async fn wiktionary_verdicts_skips_network_when_offline() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let _policy = crate::transport::TestGlobalPolicyGuard::set_offline(true);
        let words = vec!["Dijkstra".to_string(), "Voronoi".to_string()];
        let (found, unchecked) = wiktionary_verdicts(&words).await;
        assert!(found.is_empty());
        assert_eq!(unchecked, words);
    }
}
