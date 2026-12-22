use super::*;

#[test]
fn round_trips_the_path_without_holders() {
    let path = r"C:\Mes dossiers\été à côté\fichier.txt";
    let bytes = encode(42, path, &ScanResult { holders: Vec::new(), not_inspectable: 3 });
    let m = decode(&bytes).unwrap();
    assert_eq!(m.helper_pid, 42);
    assert_eq!(m.path, path);
    assert!(m.result.holders.is_empty());
    assert_eq!(m.result.not_inspectable, 3);
}
