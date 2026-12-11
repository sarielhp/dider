use regex::Regex;
use std::sync::LazyLock;

pub static OCR_REPLACEMENTS: &[(&str, &str)] = &[
    ("TAP.JAN", "TARJAN"),
    ("TAP. JAN", "TARJAN"),
    ("TAPJAN", "TARJAN"),
    ("Syrup.", "Symp."),
    ("Imaoing", "Imaging"),
    ("Macti.", "Mach."),
    ("Aloorithms", "Algorithms"),
    ("Theorieder", "Theorie der"),
    ("konvexenKdrper", "konvexen Körper"),
    ("CambridgeUniversity", "Cambridge University"),
    ("introductionto", "introduction to"),
    ("thetheoryof", "the theory of"),
    ("ofnumbers", "of numbers"),
    ("problei.rs", "problems"),
    ("Com@exify", "Complexity"),
    ("Comguter", "Computer"),
    ("su&nct", "succinct"),
    ("partmonmg", "partitioning"),
    ("algonthrns", "algorithms"),
    ("algonthm", "algorithm"),
    ("Algonthms", "Algorithms"),
    ("nonlmear", "nonlinear"),
    ("TheArt", "The Art"),
    ("lnform ProcessingLetters", "Information Processing Letters"),
    (
        "lnform Processing Letters",
        "Information Processing Letters",
    ),
    (
        "lnform. Processing Letters",
        "Information Processing Letters",
    ),
    ("lnform. Process. Lett.", "Information Processing Letters"),
    ("Disaete", "Discrete"),
    ("Computatlonal", "Computational"),
    ("Cornput", "Comput"),
    ("Cornput.", "Comput."),
    ("Cornputer", "Computer"),
    ("SIAMJ.", "SIAM J."),
    ("ACMTrans.", "ACM Trans."),
    ("Commun.ACM", "Commun. ACM"),
    ("Proe.", "Proc."),
    ("Ann.Math.", "Ann. Math."),
    ("DiscreteComput.", "Discrete Comput."),
    ("1EEE", "IEEE"),
    ("IEEF", "IEEE"),
    ("ProximityQueues", "Proximity Queries"),
    ("Proxmnty Queues", "Proximity Queries"),
    ("CbIects", "Objects"),
    ("Katevenls", "Katevenis"),
    ("SCqum", "Séquin"),
    ("WiIhams", "Williams"),
    ("Flredman", "Friedman"),
    ("Frmedman", "Friedman"),
    ("Huulchs", "Hinrichs"),
    ("Nlevergelt", "Nievergelt"),
    ("Robmson", "Robinson"),
    ("Rubenstem", "Rubinstein"),
    ("Edelbepg", "Edelberg"),
    ("fixedradius", "fixed-radius"),
    ("I.&S!!", "VLSI"),
    ("Trondhem", "Trondheim"),
    ("UCE /ERL", "UCB/ERL"),
    ("Electromcs", "Electronics"),
    ("Q&forma", "California"),
    ("Berkrley", "Berkeley"),
    ("tierarches", "hierarchies"),
    ("Thew Apphcatlon", "Their Application"),
    ("Predicate Flies", "Predicate Files"),
    ("Zumh", "Zurich"),
    ("Informat&", "Informatik"),
    ("bm'oduetion", "Introduction"),
    ("G o o d m a n", "Goodman"),
    ("D i r e c t i o n s", "Directions"),
    ("D e t e r m i n e d", "Determined"),
    ("Erd6s", "Erdős"),
    ("Grtinbaum", "Grünbaum"),
    ("Griinbaum", "Grünbaum"),
    ("Grlinbaum", "Grünbaum"),
    ("Geom. Dedieata", "Geometriae Dedicata"),
    ("Fre:eman", "Freeman"),
    ("HGCHBAUM", "HOCHBAUM"),
    ("Geomety", "Geometry"),
    ("ComputationaJ", "Computational"),
    ("‘YaIe", "Yale"),
    ("Th. Ottmana", "Th. Ottmann"),
    ("Sfructures", "Structures"),
    ("Gauwian", "Gaussian"),
    ("Lyuatemik", "Lyusternik"),
    ("Polydedra", "Polyhedra"),
    ("‘htte", "Tutte"),
    ("IXangulationa", "Triangulations"),
    ("Cenrw", "Census"),
    ("Houndafor", "Bounds for"),
    ("Probled", "Problems"),
    ("Polytopea", "Polytopes"),
    ("Grimeon", "Grimson"),
    ("Steinits", "Steinitz"),
    ("Sehorr", "Schorr"),
    ("Khacian", "Khachiyan"),
    ("ofpolygonal", "of polygonal"),
    ("['roe.", "Proc."),
    ("Lasko~vski", "Laskowski"),
    ("Pointsin", "Points in"),
    ("t977", "1977"),
    ("IQ67", "1967"),
    ("IQ62", "1962"),
    ("Sot. Janos Bolyai", "Soc. Janos Bolyai"),
    ("Janos Bolyai", "János Bolyai"),
    ("Gyarfas", "Gyárfás"),
    ("Sets ofn", "Sets of n"),
    ("Proe.", "Proc."),
    ("Soe.", "Soc."),
    ("I980", "1980"),
    ("namework", "Framework"),
    ("Annud", "Annual"),
    ("Symposiumon", "Symposium on"),
    ("ComputerScience", "Computer Science"),
    ("Image9", "Images"),
    ("ihceed~~8", "Proceedings"),
    ("Sewnth", "Seventh"),
    ("Depth &om", "Depth from"),
    ("Optimiration", "Optimization"),
    ("Algorithma", "Algorithms"),
    ("Steiglitr", "Steiglitz"),
    ("AcademicPreq", "Academic Press"),
    ("CACA4", "CACM"),
    ("Diieneion#", "Dimensions"),
    ("Setr of Pointr", "Sets of Points"),
    ("Minkowrki", "Minkowski"),
    ("Ger. Wire.", "Ges. Wiss."),
    ("lQ8-219", "198-219"),
    ("Opticd", "Optical"),
    ("138144", "138-144"),
    ("Object8", "Objects"),
    ("Spqce~", "Spaces"),
    ("9% Intersection", "The Intersection"),
    ("ODeterminingObject", "Determining Object"),
    ("Ektended", "Extended"),
    (", l A ", ", A "),
    ("‘Triangulations", "Triangulations"),
    ("‘IXangulationa", "Triangulations"),
    ("Journd", "Journal"),
];

fn map_ocr_confusable_digits(token: &str) -> String {
    token
        .chars()
        .map(|c| match c {
            'O' | 'o' => '0',
            'l' | 'I' | '|' => '1',
            'S' | 's' => '5',
            other => other,
        })
        .collect()
}

fn repair_ocr_year_tokens(text: &str) -> String {
    static OCR_YEAR_TOKEN_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b([0-9OolIS|]{4})\b").unwrap());
    OCR_YEAR_TOKEN_RE
        .replace_all(text, |caps: &regex::Captures| {
            let token = &caps[1];
            let has_digit = token.chars().any(|c| c.is_ascii_digit());
            let all_digit = token.chars().all(|c| c.is_ascii_digit());
            if !has_digit || all_digit {
                return token.to_string();
            }
            let mapped = map_ocr_confusable_digits(token);
            if mapped.starts_with("18") || mapped.starts_with("19") || mapped.starts_with("20") {
                mapped
            } else {
                token.to_string()
            }
        })
        .to_string()
}

fn repair_ocr_page_tokens(text: &str) -> String {
    static OCR_PAGE_TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:pp\.?|pages?|p\.)\s*([0-9OolIS|]{1,5}(?:\s*[-–—]\s*[0-9OolIS|]{1,5})?)",
        )
        .unwrap()
    });
    OCR_PAGE_TOKEN_RE
        .replace_all(text, |caps: &regex::Captures| {
            let numeric = &caps[1];
            if !numeric
                .chars()
                .any(|c| matches!(c, 'O' | 'o' | 'l' | 'I' | 'S' | 's' | '|'))
            {
                return caps[0].to_string();
            }
            let mapped = map_ocr_confusable_digits(numeric);
            caps[0].replacen(numeric, &mapped, 1)
        })
        .to_string()
}

pub fn repair_common_ocr_tokens(s: &str) -> String {
    static OF_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bo\s+f\b").unwrap());
    static OCR_YEAR_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b1\s+(9\d{2})\b").unwrap());
    let unglued = crate::matcher::Matcher::repair_glued_and(s);
    // Expand PDF ligature code points (ﬁ, ﬂ, ...) to plain letters.
    let mut text = unglued;
    for (ligature, expansion) in [
        ('\u{fb00}', "ff"),
        ('\u{fb01}', "fi"),
        ('\u{fb02}', "fl"),
        ('\u{fb03}', "ffi"),
        ('\u{fb04}', "ffl"),
        ('\u{fb05}', "st"),
        ('\u{fb06}', "st"),
    ] {
        text = text.replace(ligature, expansion);
    }
    for (src, dst) in OCR_REPLACEMENTS {
        if !text.contains(src) {
            continue;
        }
        text = if src.bytes().all(|b| b.is_ascii_digit()) {
            replace_standalone_number(&text, src, dst)
        } else {
            text.replace(src, dst)
        };
    }
    if OF_RE.is_match(&text) {
        text = OF_RE.replace_all(&text, "of").to_string();
    }
    if OCR_YEAR_RE.is_match(&text) {
        text = OCR_YEAR_RE.replace_all(&text, "1$1").to_string();
    }
    let text = repair_ocr_page_tokens(&text);
    let text = repair_ocr_year_tokens(&text);
    repair_misread_modern_year(&text)
}

/// OCR often reads a 9 as a 5, turning "1983" into "1583". A 15xx number is
/// rewritten to 19xx only when all of these hold: the reference names a
/// modern venue (IEEE, ACM, SIAM, Proc., Symposium, ...); it has no other
/// year in 1600-2099; and the number stands in a year position, either
/// parenthesized `(15xx)` or last in the reference (`, 15xx` / ` 15xx.`),
/// not right after vol./pp./no. Volume and page numbers such as
/// "vol. 1530" or "44 (1998) 1525." and a genuine early modern citation
/// such as "Clavius, 1583" are left untouched.
fn repair_misread_modern_year(text: &str) -> String {
    static MODERN_VENUE_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(IEEE|ACM|SIAM|Proc\.|Proceedings|Sympos|Symposium|Conference|Conf\.|Journal|Trans\.|Comput)").unwrap()
    });
    static OTHER_YEAR_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:^|[^\d])(?:1[6-9]|20)\d{2}(?:$|[^\d])").unwrap());
    static YEAR_SLOT_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\((15\d{2})\)|(?:^|[\s,])(15\d{2})\.?\s*$").unwrap());
    static COUNTER_BEFORE_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:vols?|pp?|nos?|nr|pages?|issue)\.?[\s,]*$").unwrap()
    });
    if !MODERN_VENUE_RE.is_match(text) || OTHER_YEAR_RE.is_match(text) {
        return text.to_string();
    }
    let mut out = text.to_string();
    let slots: Vec<_> = YEAR_SLOT_RE
        .captures_iter(text)
        .filter_map(|c| c.get(1).or_else(|| c.get(2)))
        .filter(|m| !COUNTER_BEFORE_RE.is_match(text[..m.start()].trim_end_matches('(')))
        .map(|m| m.start())
        .collect();
    for start in slots {
        out.replace_range(start..start + 2, "19");
    }
    out
}

/// Replaces a purely numeric OCR token only where it stands alone, so page
/// ranges ("1575-1583"), DOIs ("10.1145/1381445") and longer numbers keep
/// their digits.
fn replace_standalone_number(text: &str, src: &str, dst: &str) -> String {
    let glued_before = |c: char| c.is_alphanumeric() || matches!(c, '-' | '–' | '/' | '.');
    let glued_after = |c: char| c.is_alphanumeric() || matches!(c, '-' | '–' | '/');
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (pos, _) in text.match_indices(src) {
        let end = pos + src.len();
        let before_ok = text[..pos]
            .chars()
            .next_back()
            .is_none_or(|c| !glued_before(c));
        let after_ok = text[end..].chars().next().is_none_or(|c| !glued_after(c));
        if before_ok && after_ok {
            out.push_str(&text[last..pos]);
            out.push_str(dst);
            last = end;
        }
    }
    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_numeric_ocr_repairs_do_not_corrupt_pages_or_dois() {
        // 15xx becomes 19xx only next to a modern venue name.
        let year = "Clavius, Romani calendarii, 1583";
        assert_eq!(repair_common_ocr_tokens(year), year);
        assert_eq!(
            repair_common_ocr_tokens("Proc. 24th IEEE FOCS, 1583"),
            "Proc. 24th IEEE FOCS, 1983"
        );
        assert_eq!(
            repair_common_ocr_tokens("SIAM J. Comput. 9 (1580) 1-5"),
            "SIAM J. Comput. 9 (1980) 1-5"
        );
        let pages = "J. Comput. 12 (1990) 1575-1583.";
        assert_eq!(repair_common_ocr_tokens(pages), pages);
        let doi = "doi:10.1145/1381445.1381450";
        assert_eq!(repair_common_ocr_tokens(doi), doi);
        assert_eq!(repair_common_ocr_tokens("pp. 138144"), "pp. 138-144");
        assert_eq!(
            repair_common_ocr_tokens("item 21381448 x"),
            "item 21381448 x"
        );
    }

    #[test]
    fn test_ocr_year_rule_keeps_volume_and_page_numbers() {
        for kept in [
            "In Proc. ESA, Lect. Notes Comput. Sci., vol. 1530, Springer, 1998.",
            "IEEE Trans. Inform. Theory, 44 (1998) 1525.",
            "Proc. 9th ACM Sympos. Comput. Geom., vol. 1530",
            "Proc. 9th ACM Sympos. Comput. Geom., pp. 1530.",
            "IEEE Trans. Comput., no. (1530)",
            "IEEE Trans. Comput. 1530, 12-20",
        ] {
            assert_eq!(repair_common_ocr_tokens(kept), kept);
        }
        assert_eq!(
            repair_common_ocr_tokens("J. ACM 12 (1572) 1-9; reprinted, 1583."),
            "J. ACM 12 (1972) 1-9; reprinted, 1983."
        );
    }

    #[test]
    fn test_genuine_aaai_88_is_preserved() {
        assert_eq!(
            repair_common_ocr_tokens("Proc. AAAI-88, pp. 1-5"),
            "Proc. AAAI-88, pp. 1-5"
        );
    }

    #[test]
    fn test_correct_text_and_real_names_are_never_rewritten() {
        for correct in [
            "Geom. Dedicata 12 (1982)",
            "Discrete Comput. Geom. 3 (1988)",
            "CAREY, M. R. and others",
            "M. I. Shames, Elastic Analysis",
            "H. Mauer and K. Lee",
        ] {
            assert_eq!(repair_common_ocr_tokens(correct), correct);
        }
        assert_eq!(repair_common_ocr_tokens("algonthm 1EEE"), "algorithm IEEE");
    }
}
