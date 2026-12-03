use super::*;

#[test]
fn test_parse_gallica_sru_mock_xml() {
    let mock_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<srw:searchRetrieveResponse xmlns:srw="http://www.loc.gov/zing/srw/" xmlns:dc="http://purl.org/dc/elements/1.1/">
    <srw:numberOfRecords>1</srw:numberOfRecords>
    <srw:records>
        <srw:record>
            <srw:recordData>
                <dc:title>Journal de mathématiques pures et appliquées</dc:title>
                <dc:creator>Liouville, Joseph</dc:creator>
                <dc:creator>Bienaymé, Irénée-Jules</dc:creator>
                <dc:date>1853</dc:date>
                <dc:identifier>https://gallica.bnf.fr/ark:/12148/cb343487840/date</dc:identifier>
            </srw:recordData>
        </srw:record>
    </srw:records>
</srw:searchRetrieveResponse>"#;

    let cands = GallicaResolver::parse_gallica_sru_response(
        mock_xml,
        "Considérations à l'appui de la découverte de Laplace",
        Some("Bienaymé"),
        Some("1853"),
    );

    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].source, "gallica");
    assert_eq!(
        cands[0].url.as_deref(),
        Some("https://gallica.bnf.fr/ark:/12148/cb343487840/date")
    );
    assert_eq!(cands[0].year.as_deref(), Some("1853"));
}

#[test]
fn test_parse_gallica_sru_no_records() {
    let mock_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<srw:searchRetrieveResponse xmlns:srw="http://www.loc.gov/zing/srw/">
    <srw:numberOfRecords>0</srw:numberOfRecords>
    <srw:records/>
</srw:searchRetrieveResponse>"#;

    let cands = GallicaResolver::parse_gallica_sru_response(
        mock_xml,
        "Some Title",
        Some("Some Author"),
        Some("1900"),
    );

    assert!(cands.is_empty());
}
