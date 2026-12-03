use super::*;

#[test]
fn expands_initials_and_adds_middle_names() {
    assert_eq!(
        merge_author_names(
            "Knuth, D. and L. Lamport",
            "Donald Ervin Knuth and Leslie Lamport"
        ),
        Some("Knuth, Donald Ervin and Lamport, Leslie".to_string())
    );
    assert_eq!(
        merge_author_names("Donald Knuth", "D. E. Knuth"),
        Some("Knuth, Donald E.".to_string())
    );
}

#[test]
fn preserves_full_names_when_sources_have_initials() {
    assert_eq!(
        merge_author_names("Donald Ervin Knuth", "D. E. Knuth"),
        None
    );
    assert_eq!(merge_author_names("Donald E. Knuth", "D. Knuth"), None);
}

#[test]
fn matches_reordered_authors_without_reordering_entry() {
    assert_eq!(
        merge_author_names(
            "D. Knuth and L. Lamport",
            "Leslie Lamport and Donald E. Knuth"
        ),
        Some("Knuth, Donald E. and Lamport, Leslie".to_string())
    );
}

#[test]
fn refuses_incompatible_names_and_incomplete_lists() {
    assert_eq!(merge_author_names("John Smith", "James Smith"), None);
    assert_eq!(merge_author_names("J. Smith", "Albert Smith"), None);
    assert_eq!(
        merge_author_names("J. Smith and J. Smith", "John Smith and James Smith"),
        None
    );
    assert_eq!(
        merge_author_names("D. Knuth and L. Lamport", "Donald Knuth"),
        None
    );
}

#[test]
fn preserves_particles_suffixes_accents_and_hyphens() {
    assert_eq!(
        merge_author_names(
            "de la Vallée Poussin, C. J.",
            "de la Vallée Poussin, Charles Jean"
        ),
        Some("de la Vallée Poussin, Charles Jean".to_string())
    );
    assert_eq!(
        merge_author_names("Smith, Jr., J.", "Smith, Jr., John Paul"),
        Some("Smith, Jr., John Paul".to_string())
    );
    assert_eq!(
        merge_author_names("I.-J. Bienaymé", "Irénée-Jules Bienaymé"),
        Some("Bienaymé, Irénée-Jules".to_string())
    );
}

#[test]
fn preserves_protected_organization_names() {
    assert_eq!(
        merge_author_names(
            "{Research and Development} and D. Knuth",
            "{Research and Development} and Donald Knuth"
        ),
        Some("{Research and Development} and Knuth, Donald".to_string())
    );
}

#[test]
fn merges_mixed_full_names_and_initials_without_losing_middle_names() {
    assert_eq!(
        merge_author_names("Donald E. Knuth", "D. Ervin Knuth"),
        Some("Knuth, Donald Ervin".to_string())
    );
    assert_eq!(
        merge_author_names("Jean-Pierre Smith", "J.-P. A. Smith"),
        Some("Smith, Jean-Pierre A.".to_string())
    );
}
