use super::*;

#[test]
fn query_round_trips_and_rejects_bad_input() {
    let (title, name) = (r#"Suppression d'un élément de "a b""#, r#"été " --reply 1.txt"#);
    let hex = encode_query(title, name, "1222122026");
    assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(decode_query(&hex), Some((title.into(), name.into(), "1222122026".into())));
    assert_eq!(decode_query(&hex[1..]), None);
    assert_eq!(decode_query("zz"), None);
    assert_eq!(decode_query("+f"), None);
    assert_eq!(decode_query("610062"), None);
    assert_eq!(decode_query("6100620063006400"), None);
}
