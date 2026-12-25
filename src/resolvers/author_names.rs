use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::Candidate;
use biblatex::{Bibliography, Person};

/// Add only compatible given-name information; never replace an author list.
pub(super) fn enrich_author_names(entry: &mut BibEntry, cand: &Candidate) -> bool {
    let candidate = cand.authors.join(" and ");
    if candidate.trim().is_empty() {
        return false;
    }
    let Some(existing) = entry.fields.get("author").filter(|a| !a.trim().is_empty()) else {
        entry.fields.insert("author".to_string(), candidate);
        return true;
    };
    let Some(enriched) = merge_author_names(existing, &candidate) else {
        return false;
    };
    entry.fields.insert("author".to_string(), enriched);
    true
}

pub(super) fn merge_author_names(existing: &str, candidate: &str) -> Option<String> {
    let originals = parse_names(existing)?;
    let candidates = parse_names(candidate)?;
    if originals.len() != candidates.len() {
        return None;
    }
    let mut names = split_names(existing);
    if names.len() != originals.len() {
        return None;
    }
    let mut changed = false;
    for (index, original) in originals.iter().enumerate() {
        let matching: Vec<_> = candidates
            .iter()
            .filter(|person| same_family(original, person))
            .collect();
        // Repeated surnames cannot safely be matched by surname alone.
        if matching.len() != 1
            || originals
                .iter()
                .filter(|p| same_family(original, p))
                .count()
                != 1
        {
            continue;
        }
        let Some(given) = merge_given_names(&original.given_name, &matching[0].given_name) else {
            continue;
        };
        let family = format!("{} {}", original.prefix, original.name);
        names[index] = if original.suffix.is_empty() {
            format!("{}, {}", family.trim(), given)
        } else {
            format!("{}, {}, {}", family.trim(), original.suffix, given)
        };
        changed = true;
    }
    changed.then(|| names.join(" and "))
}

fn parse_names(value: &str) -> Option<Vec<Person>> {
    // Invalid names are left unchanged rather than guessed at.
    let source = format!("@misc{{names, author = {{{value}}}}}");
    let Ok(bib) = Bibliography::parse(&source) else {
        return None;
    };
    let Ok(names) = bib.get("names")?.author() else {
        return None;
    };
    Some(names)
}

fn same_family(left: &Person, right: &Person) -> bool {
    let family = |p: &Person| Matcher::normalize_text(&format!("{} {}", p.prefix, p.name));
    family(left) == family(right)
        && Matcher::normalize_text(&left.suffix) == Matcher::normalize_text(&right.suffix)
}

fn name_parts(name: &str) -> Vec<&str> {
    name.split([' ', '.', '-'])
        .filter(|part| !part.is_empty())
        .collect()
}

fn merge_given_names(existing: &str, candidate: &str) -> Option<String> {
    let old = name_parts(existing);
    let new = name_parts(candidate);
    let mut merged = Vec::new();
    let mut changed = false;
    for (index, part) in new.iter().enumerate() {
        let Some(previous) = old.get(index) else {
            merged.push((*part).to_string());
            changed = true;
            continue;
        };
        let left = Matcher::normalize_text(previous);
        let right = Matcher::normalize_text(part);
        if left == right {
            merged.push((*previous).to_string());
            continue;
        }
        if left.chars().next() != right.chars().next()
            || (left.chars().count() > 1 && right.chars().count() > 1)
        {
            return None;
        }
        let expanded = right.chars().count() > left.chars().count();
        merged.push(if expanded { *part } else { *previous }.to_string());
        changed |= expanded;
    }
    merged.extend(old.iter().skip(new.len()).map(|part| (*part).to_string()));
    if !changed {
        return None;
    }
    // Preserve punctuation (including hyphens) when the source supplies every part.
    if merged == new {
        return Some(candidate.to_string());
    }
    let mut result = String::new();
    for (index, part) in merged.iter().enumerate() {
        if index > 0 {
            let hyphen = hyphen_before(existing, index) || hyphen_before(candidate, index);
            result.push(if hyphen { '-' } else { ' ' });
        }
        result.push_str(part);
        if Matcher::normalize_text(part).chars().count() == 1 {
            result.push('.');
        }
    }
    Some(result)
}

fn hyphen_before(name: &str, index: usize) -> bool {
    let mut count = 0;
    let groups: Vec<_> = name.split('-').collect();
    for group in groups.iter().take(groups.len().saturating_sub(1)) {
        count += name_parts(group).len();
        if count == index {
            return true;
        }
    }
    false
}

fn split_names(value: &str) -> Vec<String> {
    let mut depth: usize = 0;
    let mut start = 0;
    let mut names = Vec::new();
    for (index, character) in value.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        let tail = &value[index..];
        if depth == 0
            && tail.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("and"))
            && value[..index].ends_with(char::is_whitespace)
            && tail[3..].starts_with(char::is_whitespace)
        {
            names.push(value[start..index].trim().to_string());
            start = index + 3;
        }
    }
    names.push(value[start..].trim().to_string());
    names
}

#[cfg(test)]
#[path = "author_names_tests.rs"]
mod tests;
