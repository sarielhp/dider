#[allow(unused_imports)]
use super::*;

#[test]
fn test_parse_0041_references() {
    let refs = [
        "1   M      Astrahan, et aI ,    System     R* Relational    Approach     to Database Management,     AC.@ Runsactzons      MZ Database &stems       1, 2 (June 1976) 97-137",
        "2   R      Bayer    and      E    McCrelght, Orgamzation      and Mamtenance        of Large Ordered Indices, Proc         1970 ACM-SIGFTDET    WOrkshop          on   Data lkscrzphon   and Access,           Houston, Texas, Nov. 1970, 107-141",
        "3    J L Bentley, MuItldnnenslonaI  Bmary Search Trees Used for Assoclatlve Searckung,   Communications   of the ACM 18,9 (September 1975) 509517",
        "4    J L Bentley, D F. Stanat and E H WiIhams, Jr, The complexity of fixed- radius near neighbor searchmg, hzf Proc L&t 6, 6 (December 1977) 209 212",
        "5    J L Bentley and J H Flredman, Data Structures      for   Range Searchmg, ComputZng Surveys       11, 4 (December 1979) 397-409",
        "6    D Comer, The Ublqutous               B-tree, Computmg Surveys 11, 2 (1979) 121- 138",
        "7    R A Fmkel and J L Bentley, Quad Trees - A Data Structure for RetnevaI on Co oslte Keys, Acta Informutica “p ) 1-9 4, (1974",
        "8    A Guttman and M Stonebraker, Usmg a Relational      Database Management System for Computer &ded Design Data, IEEE LMubase IZkgineerkng 5, 2 (June 1982)",
        "9    G Held, M Stonebraker and E Wong, INGRES - A RelatIonal            Data Base System Proc MIPS           1975 NCC 44, (1975) 409-416",
        "10   K Huulchs and J Nlevergelt, The Gnd File A Data Structure          Designed to Support Proxmnty Queues on Spatial CbIects,     Nr      54,    Inst1tut      fur Informat&, Eldgenosslsche Techmsche Hochschule, Zumh, July 1983",
        "11. M G. H Katevenls, R. W Sherburne, D A Patterson and C H SCqum, The RISC II &cro-Archtecture,         Proc I.&S!! 83 Conference , Trondhem,            Norway, August 1983",
        "12 J K Ousterhout, Corner Stltchmg A Data Structurmg        Techmque for VLSI Layout      Tools,    Computer       Science Report      Computer       Science     Dept 82/114,      Uruverslty     of Califorma, Berkeley, 1982",
        "13. J T Robmson, The K-D-B Tree A Search        Structure       for      Large Multldimenslonal        Dynarmc     Indexes, 4CM-SIGMOD Conference         Proc , April 1981, lo-18",
        "14 M Stonebraker, B Rubenstem and A Guttman, Apphcatlon of Abstract Data Types and Abstract Indices to CAD Data       Bases,     Memorandum          No UCE /ERL M83/3, Electromcs Research Laboratory,     Umverslty of Q&forma, Berkrley, January 1983",
        "15 K C Wong and M Edelbepg, Interval tierarches     and Thew Apphcatlon to Predicate Flies, ACM IP)unsuctzom on lhtubuss     S&terns     2, 3 (September 1977), 223-232",
        "16. G. Yuval, Fmdmg Near Neighbors m k-dmmmcmal Space, Inf Proc L.&t 3, 4 (March 1975), 113-114",
    ];
    for (i, r) in refs.iter().enumerate() {
        let p = parse_reference(r);
        println!(
            "[{}] auth={:?} | title={:?} | yr={:?} | venue={:?}",
            i + 1,
            p.authors,
            p.title,
            p.year,
            p.venue
        );
    }
}

#[test]
fn test_parse_0046_references() {
    let r6 = "6. JOHNSON, D. S. The NP-completeness column: An ongoing guide. J. Algorithms 3,2 (June 1982), 182-195.";
    let p6 = parse_reference(r6);
    assert_eq!(p6.authors.as_deref(), Some("JOHNSON, D. S."));
    assert!(
        p6.title
            .as_deref()
            .unwrap()
            .contains("NP-completeness column: An ongoing guide")
    );
    assert_eq!(p6.year.as_deref(), Some("1982"));

    let r7 = "7. TANIMOTO, S. L., . AND FOWLER, R. J. Covering image subsets with patches. In Proceedings of the 5th International Conference on Pattern Recognition, 1980, pp. 835-839.";
    let p7 = parse_reference(r7);
    assert!(
        p7.authors.as_deref().unwrap().contains("TANIMOTO")
            && p7.authors.as_deref().unwrap().contains("FOWLER")
    );
    assert_eq!(
        p7.title.as_deref(),
        Some("Covering image subsets with patches")
    );
    assert_eq!(p7.year.as_deref(), Some("1980"));
}

#[test]
fn test_parse_0042_references() {
    let r1 = "1. Basterfield, J. G. and Kelly, L. M. : ~A Characterization of Sets of n Points which Determine n Hyperplanes'. Proc. Cambridge Phil. Soc. 64 (1968), 585-588.";
    let (_label, text) = strip_leading_label(r1);
    let (pages, text_no_pages) = extract_terminal_pages(&text);
    println!(
        "is_valid_author_prefix: {}",
        is_valid_author_prefix("Basterfield, J. G. and Kelly, L. M.")
    );
    println!(
        "split_authors_by_delimiter: {:?}",
        split_authors_by_delimiter(&text_no_pages)
    );
    println!(
        "split_authors_from_rest: {:?}",
        split_authors_from_rest(&text_no_pages)
    );
    println!(
        "math_res: {:?}",
        try_parse_math_citation(&text_no_pages, pages.is_some())
    );
    println!(
        "extract_author_title_venue: {:?}",
        extract_author_title_venue(&text, Some("1968"))
    );
    let p1 = parse_reference(r1);
    println!("p1 parsed: {:?}", p1);
    assert!(
        p1.authors.as_deref().unwrap().contains("Basterfield")
            && p1.authors.as_deref().unwrap().contains("Kelly")
    );
    assert!(
        p1.title
            .as_deref()
            .unwrap()
            .contains("Characterization of Sets of n Points")
    );
    assert_eq!(p1.year.as_deref(), Some("1968"));

    let r2 = "2. de Bruijn, N. G. and Erdős, P.: \"On a Combinatorial Problem'. Neder. Akad. Wetensch. Proc. 51 (1948), 1277-1279";
    let p2 = parse_reference(r2);
    assert!(
        p2.authors.as_deref().unwrap().contains("de Bruijn")
            && p2.authors.as_deref().unwrap().contains("Erdős")
    );
    assert_eq!(p2.title.as_deref(), Some("On a Combinatorial Problem"));
    assert_eq!(p2.year.as_deref(), Some("1948"));

    let r3 = "3. Coxeter, H. S. M. : Introduction to Geometry. Wiley, New York, 1969.";
    let p3 = parse_reference(r3);
    assert!(p3.authors.as_deref().unwrap().contains("Coxeter"));
    assert_eq!(p3.title.as_deref(), Some("Introduction to Geometry"));
    assert_eq!(p3.year.as_deref(), Some("1969"));

    let r7 = "7. Grünbaum, B.: 'Arrangements and Spreads'. CBMS Regional Conf. Ser. in Math., No. 10. Amer. Math. Soc., Providence, 1972.";
    let p7 = parse_reference(r7);
    assert!(p7.authors.as_deref().unwrap().contains("Grünbaum"));
    assert_eq!(p7.title.as_deref(), Some("Arrangements and Spreads"));
    assert_eq!(p7.year.as_deref(), Some("1972"));

    let r9 = "9. Jamison, R. E. : \"Structure of Slope-Critical Configurations' Geometriae Dedicata (to appear).";
    let p9 = parse_reference(r9);
    assert!(p9.authors.as_deref().unwrap().contains("Jamison"));
    assert_eq!(
        p9.title.as_deref(),
        Some("Structure of Slope-Critical Configurations")
    );
}

#[test]
fn test_parse_0049_references() {
    let r3 = "3. K. R. Sloan, Jr., Analysis of \"Dot Product Space\" Shape Descriptions, IEEE Trans. on Pattern Analysis and Machine Intelligence, PAMI-4(1 ):87-90 (January 1982).";
    let p3 = parse_reference(r3);
    println!("p3 parsed: {:?}", p3);

    let r4 = "4. G. T. Toussaint, Solving Geometric Problems with the \"Rotating Calipers,\" ['roe. of IEEE MELECON 83, Athens, Greece (May 1983).";
    let p4 = parse_reference(r4);
    println!("p4 parsed: {:?}", p4);

    let r8 = "8. F. P. Preparata and S. J. Hong, Convex Hulls of Finite Sets of Points in Two and Three Dimensions, Commun. of the ACM, 20:87-93 (October t977).";
    let p8 = parse_reference(r8);
    println!("p8 parsed: {:?}", p8);
}

#[test]
fn test_parse_0047_references() {
    let r13 = "13. M. I. Shamos, Computational geometry, Doctoral Dissertation,‘Yale Univ., 1978.";
    let p13 = parse_reference(r13);
    assert_eq!(p13.authors.as_deref(), Some("M. I. Shamos"));
    assert_eq!(p13.title.as_deref(), Some("Computational geometry"));
    assert_eq!(p13.year.as_deref(), Some("1978"));
    let entry13 = p13.synthesize_entry();
    assert_eq!(entry13.entry_type, "phdthesis");

    let r14 = "14. S. H. Unger, Pattern detection and recognition, Proc. IRE 47: 1737-1752 (1959).";
    let p14 = parse_reference(r14);
    assert_eq!(p14.authors.as_deref(), Some("S. H. Unger"));
    assert_eq!(
        p14.title.as_deref(),
        Some("Pattern detection and recognition")
    );
    assert_eq!(p14.year.as_deref(), Some("1959"));
}

#[test]
fn test_parse_0045_references() {
    let r4 = "[4] E.L. Lawler, Combinatorial Optimization: Networks and Matroids (Holt, Rinehart & Winston, New York, 1976).";
    let p4 = parse_reference(r4);
    println!("p4 parsed: {:?}", p4);
    assert_eq!(p4.authors.as_deref(), Some("E.L. Lawler"));
    assert_eq!(
        p4.title.as_deref(),
        Some("Combinatorial Optimization: Networks and Matroids")
    );

    let r6 = "[6] C.H. Papadimitriou and Steiglitz, Combinatorial Optimization: Algorithms and Complexity (Prentice-Hall, Englewood Cliffs, N J, 1982).";
    let p6 = parse_reference(r6);
    println!("p6 parsed: {:?}", p6);
    assert_eq!(
        p6.authors.as_deref(),
        Some("C.H. Papadimitriou and Steiglitz")
    );
    assert_eq!(
        p6.title.as_deref(),
        Some("Combinatorial Optimization: Algorithms and Complexity")
    );
}

#[test]
fn test_parse_0043_ref6() {
    let r6 = "[6] A. Gyarfas and J. Lehel, A Helly-type problem in trees, Colloq. Math. Sot. Janos Bolyai 4 (1970) 571-584.";
    let p6 = parse_reference(r6);
    assert_eq!(p6.authors.as_deref(), Some("A. Gyárfás and J. Lehel"));
    assert_eq!(p6.title.as_deref(), Some("A Helly-type problem in trees"));
}

#[test]
fn test_parse_0044_references() {
    let r7 = "[7] L. Guibas, L. Ramshaw, and J. Stolfi, ‘A Kinetic namework for Computational Geometry#, Proc. of the 24th Annud IEEE Symposiumon Foundation of ComputerScience, 1583";
    let p7 = parse_reference(r7);
    assert_eq!(p7.year.as_deref(), Some("1983"));
    assert_eq!(
        p7.title.as_deref(),
        Some("A Kinetic Framework for Computational Geometry")
    );

    let r20 = "[20] W.T. ‘htte, l A Cenrw of Planar ‘IXangulationa’, Canadian Journd of Math., vol. 14, pp. 21-38, IQ62";
    let p20 = parse_reference(r20);
    assert_eq!(p20.year.as_deref(), Some("1962"));
    assert_eq!(p20.authors.as_deref(), Some("W.T. Tutte"));
    assert_eq!(
        p20.title.as_deref(),
        Some("A Census of Planar Triangulations")
    );
}

#[test]
fn test_parse_0003_references() {
    let r1 = "[1] J. Ziv and A. Lempel. A universal algorithm for sequential data compression. IEEE Transactions on Information Theory. Vol. IT-23, No. 3, May 1977, pp. 337–343.";
    let p1 = parse_reference(r1);
    assert_eq!(p1.authors.as_deref(), Some("J. Ziv and A. Lempel"));
    assert_eq!(
        p1.title.as_deref(),
        Some("A universal algorithm for sequential data compression")
    );
    assert_eq!(p1.year.as_deref(), Some("1977"));
    assert_eq!(p1.pages.as_deref(), Some("337-343"));

    let r3 = "[3] T. Bell, I. H. Witten, and J.G. Cleary. Modeling for text compression. ACM Computing Surveys, Vol. 21, No. 4, December 1989, pp. 557–589.";
    let p3 = parse_reference(r3);
    assert_eq!(
        p3.authors.as_deref(),
        Some("T. Bell, I. H. Witten, and J.G. Cleary")
    );
    assert_eq!(p3.title.as_deref(), Some("Modeling for text compression"));
    assert_eq!(p3.year.as_deref(), Some("1989"));

    let r4 = "[4] J.L. Bentley, D.D. Sleator, R.E. Tarjan, and V.K. Wei. A locally adaptive data compression algorithm. Communications of the ACM, Vol. 29, No. 4, April 1986, pp. 320–330.";
    let p4 = parse_reference(r4);
    assert_eq!(
        p4.authors.as_deref(),
        Some("J.L. Bentley, D.D. Sleator, R.E. Tarjan, and V.K. Wei")
    );
    assert_eq!(
        p4.title.as_deref(),
        Some("A locally adaptive data compression algorithm")
    );

    let r8 = "[8] L. Glassman, D. Grinberg, C. Hibbard, J. Meehan, L. Guarino Reid, and M-C. van Leunen. Hector: Connecting Words with Definitions. Proceedings of the 8th Annual Conference...";
    let p8 = parse_reference(r8);
    assert!(p8.authors.as_deref().unwrap().contains("van Leunen"));
    assert_eq!(
        p8.title.as_deref(),
        Some("Hector: Connecting Words with Definitions")
    );
}
