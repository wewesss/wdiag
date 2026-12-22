use super::*;
use windows::Win32::System::LibraryLoader::LoadLibraryW;

#[test]
fn recognises_only_the_in_use_texts() {
    unsafe { LoadLibraryW(w!("shell32.dll")) }.unwrap();
    let texts = in_use_texts();
    assert!(!texts.is_empty());
    for text in texts {
        assert!(says_in_use(&text.replace("%1", "app")), "{text}");
    }
    assert!(!says_in_use(""));
    assert!(!says_in_use("Vous devez disposer des droits d'administrateur pour supprimer ce fichier"));
}
