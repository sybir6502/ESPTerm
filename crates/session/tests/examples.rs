//! Przykładowe pliki z `examples/sdcard` muszą się wczytywać i przechodzić walidację.

use session::Store;

#[test]
fn example_sd_card_is_valid() {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/sdcard/vga32term"
    );
    let store = Store::new(root);
    store.load_config().expect("config.toml");
    let list = store.list_sessions().unwrap();
    assert_eq!(list.len(), 4);
    for (id, s) in list {
        let s = s.unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(s.validate().is_empty(), "{id}: {:?}", s.validate());
    }
}
