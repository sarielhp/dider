use super::*;

#[test]
fn test_clean_latex_ampersands() {
    assert_eq!(clean_latex_ampersands("A & B"), "A \\& B");
    assert_eq!(clean_latex_ampersands("A \\& B"), "A \\& B");
    assert_eq!(clean_latex_ampersands("&test"), "\\&test");
}

#[test]
fn test_strip_html_tags_and_ampersands() {
    assert_eq!(
        strip_html_tags("<i>Discrete</i> &amp; Computational Geometry"),
        "Discrete \\& Computational Geometry"
    );
    assert_eq!(
        strip_html_tags("Robotics: Science & Systems"),
        "Robotics: Science \\& Systems"
    );
}
