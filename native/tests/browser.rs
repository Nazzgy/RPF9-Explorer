use rpf9_explorer::names::Names;
use rpf9_explorer::types::{Item, Kind, Listing, Sort};
use vicerpf_core::hash::name64;

fn file(path: &str, key: u64, index: usize) -> Item {
    Item {
        name: path.into(),
        size: index as u64 + 500,
        kind: Kind::File {
            path: "a.rpf".into(),
            base: 128,
            span: 2048,
            index,
            key,
            ext: path
                .rsplit_once('.')
                .map(|x| x.1.to_string())
                .unwrap_or_default(),
        },
    }
}

#[test]
fn flat_search_and_virtual_directories_keep_record_identity() {
    let files = vec![
        file("cars/hi.zft", 12, 0),
        file("cars/b.zdr", 12, 1),
        file("info.zmt", 76, 2),
    ];
    let root = Listing::new(vec![], files.clone());
    assert_eq!(root.items.len(), 2);
    assert_eq!(root.rows("000000000000000c", Sort::Name, false).len(), 2);
    assert_eq!(root.rows("HI.ZFT", Sort::Name, false)[0], files[0]);
    assert_eq!(root.rows("", Sort::Size, true)[0].kind, Kind::Folder);
    let nested = Listing::new(vec![root.items[0].clone()], files.clone());
    assert_eq!(nested.items[0].kind, files[0].kind);
    assert_eq!(nested.items[0].name, "hi.zft");
    assert_eq!(nested.rows("", Sort::Size, true)[0].name, "b.zdr");
    assert!(nested.rows("info", Sort::Type, false).is_empty());
}

#[test]
fn type_labels_and_sort_order() {
    let list = Listing::new(
        vec![],
        vec![
            file("settings.xml", 1, 1),
            file("g.ztd", 4, 2),
            file("a.zft", 3, 3),
            file("b.zmt", 2, 4),
        ],
    );
    let labels: Vec<_> = list
        .rows("", Sort::Type, false)
        .iter()
        .map(Item::type_label)
        .collect();
    assert_eq!(
        labels,
        [
            ".xml - Config",
            ".zmt - Metadata",
            ".zft - Model",
            ".ztd - Textures"
        ]
    );
    assert_eq!(file("x.abc", 0, 1).type_label(), ".abc - Other");
}

#[test]
fn valid_names_do_not_create_mounts_or_traverse() {
    let names = Names::parse(
        "\u{feff}// test\r\nHI/door \nhi/DOOR\n  foo-1\n../bad\nD:/b\na.rpf/b\n0000000000000000\n",
    )
    .unwrap();
    assert_eq!(names.len(), 2);
    assert_eq!(names.get(name64("hi/door")), Some("hi/door"));
    assert!(names.get(name64("../bad")).is_none());
}
