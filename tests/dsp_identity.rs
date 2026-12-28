// SPEC.md §5 – Projektets nodtyper, §6 – DSP-språk
use synthen::dsp::{compile, node_identity, with_label};

#[test]
fn rename_only_replaces_the_node_label_token() {
    let source = "// label \"test\";\nparam x \"Värde\" [0, 3]; label // namn\n \"Å\";";
    let updated = with_label(source, "Ny typ").unwrap();
    assert_eq!(updated, source.replace("\"Å\"", "\"Ny typ\""));
    assert_eq!(compile(&updated).unwrap().label.as_deref(), Some("Ny typ"));
    let unlabeled = "// label \"fake\";\nout x;";
    assert_eq!(compile(unlabeled).unwrap().label, None);
    assert_eq!(
        with_label(unlabeled, "A").unwrap(),
        format!("label \"A\";\n{unlabeled}")
    );
    assert!(compile("label \"a\"; label \"b\";").is_err());
    assert!(compile("if (1) { label \"a\"; }").is_err());
    assert!(with_label(unlabeled, "bad\"; out injected; //").is_err());
}

// SPEC.md §30 – Explicit typ för lokala DSP-variabler, §5 – Projektets nodtyper
#[test]
fn identity_keeps_the_interface_and_body_but_ignores_local_spelling() {
    let a = "fn f(x) { return x * 2; } float a = -0.; in i; out o; a = f(i); o = a;";
    let b = "label \"B\"; // comment\nfn g(y){return y*2;} float state=-0.; in i; out o; state=g(i);o=state;";
    let identity = node_identity(a).unwrap();
    assert_eq!(identity, node_identity(b).unwrap());
    for changed in [
        a.replace("-0.", "0."),
        a.replace("* 2", "* 3"),
        a.replace("out o;", "out p;").replace("o =", "p ="),
    ] {
        assert_ne!(identity, node_identity(&changed).unwrap());
    }
    assert_ne!(
        node_identity("param a;").unwrap(),
        node_identity("param b;").unwrap()
    );
}
