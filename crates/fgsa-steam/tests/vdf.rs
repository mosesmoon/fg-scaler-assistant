#![allow(clippy::unwrap_used)]
use fgsa_steam::vdf::{Value, child_ci, child_ci_mut, dump, get_ci, parse, set_ci};

const STEAM_TEXT: &str = "\"Root\"\n{\n\t\"apps\"\n\t{\n\t\t\"10\"\n\t\t{\n\t\t\t\"LaunchOptions\"\t\t\"A=\\\"b\\\" %command%\"\n\t\t}\n\t}\n}\n";

fn path<'a>(v: &'a Value, keys: &[&str]) -> &'a Value {
    keys.iter().fold(v, |n, k| get_ci(n, k).unwrap())
}

#[test]
fn roundtrip() {
    let data = parse(STEAM_TEXT).unwrap();
    assert_eq!(
        path(&data, &["Root", "apps", "10", "LaunchOptions"]).as_str(),
        Some("A=\"b\" %command%")
    );
    assert_eq!(parse(&dump(&data)).unwrap(), data);
    assert_eq!(dump(&data), STEAM_TEXT);
}

#[test]
fn duplicate_keys_preserved() {
    let data =
        parse("\"a\" \"1\"\n\"a\" \"2\"\n\"b\" { \"x\" \"1\" }\n\"b\" { \"x\" \"2\" }").unwrap();
    let Value::Map(entries) = &data else { panic!() };
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[1], ("a".into(), Value::Str("2".into())));
    assert_eq!(parse(&dump(&data)).unwrap(), data);
}

#[test]
fn nested_escapes() {
    let mut root = Value::Map(vec![]);
    let inner = child_ci_mut(&mut root, "Outer");
    set_ci(
        inner,
        "k\"ey",
        Value::Str("C:\\dir\\\"x\"\nline\ttab".into()),
    );
    let text = dump(&root);
    assert!(text.contains(r#""k\"ey""#));
    assert_eq!(parse(&text).unwrap(), root);
}

#[test]
fn conditionals_comments_unquoted() {
    let data = parse("// c\n\"a\" [$WIN32] \"1\"\nb 2\n\"c\" [$X360]\n{\n}\n").unwrap();
    assert_eq!(path(&data, &["a"]).as_str(), Some("1"));
    assert_eq!(path(&data, &["b"]).as_str(), Some("2"));
    assert!(child_ci(&data, "C").is_some());
}

#[test]
fn ci_helpers() {
    let mut data = parse("\"Apps\" { \"1\" \"x\" }").unwrap();
    assert!(get_ci(&data, "apps").is_some());
    child_ci_mut(&mut data, "APPS");
    set_ci(child_ci_mut(&mut data, "apps"), "2", Value::Str("y".into()));
    let Value::Map(e) = &data else { panic!() };
    assert_eq!(e.len(), 1);
    assert_eq!(e[0].0, "Apps");
    assert_eq!(path(&data, &["apps", "2"]).as_str(), Some("y"));
}

#[test]
fn errors() {
    assert!(parse("\"a\" {").is_err());
    assert!(parse("}").is_err());
    assert!(parse("\"a\"").is_err());
    assert!(parse("\"a").is_err());
    assert!(parse("{ }").is_err());
}
