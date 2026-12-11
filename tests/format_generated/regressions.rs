//! Minimized named regression tests for bugs found by the generator.

use super::props::assert_invariants;

#[test]
fn regression_url_and_doi_macro_references_stay_bare() {
    assert_invariants(
        "@string{EXTPROC = {https://example.org}}\n\
         @article{k, title = {T}, url = EXTPROC, doi = EXTPROC # \"10.1/x\", year = 2000}\n",
    );
}

#[test]
fn regression_long_braced_head_concatenation_is_not_wrapped() {
    assert_invariants(
        "@string{SOCG = {Proc}}\n\
         @article{k, title = {A Very Long Title About Computational Geometry and Discrete Structures} # SOCG # \" (extended)\", year = 2000}\n",
    );
}

#[test]
fn regression_preamble_braced_and_bare_macro_pieces_parse_in_both_engines() {
    assert_invariants(
        "@string{jacm = {J}}\n\
         @preamble{{a} # JACM # \"b\"}\n\
         @preamble{\"x\" # UNDEFJACM}\n\
         @article{k, title = {T}, year = 2000}\n",
    );
}

#[test]
fn regression_preamble_with_inner_quotes_reparses_in_both_engines() {
    assert_invariants(
        "@preamble{{\\newcommand{\\genq}{\"quoted\"}}}\n\
         @article{k, title = {T}, year = 2000}\n",
    );
}
