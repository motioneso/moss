use moss_shell_contract::notifications::{Notification, Notifications};

fn notice(id: &str, read: bool, href: Option<&str>) -> Notification {
    serde_json::from_value(serde_json::json!({
        "id": id, "title": "Moss reminder", "body": "Open Wellness",
        "createdAt": "2026-12-12T10:00:00.000Z", "readAt": read.then_some("2026-12-12T11:00:00.000Z"),
        "href": href, "metadata": {}
    })).unwrap()
}

#[test]
fn unread_filter_preserves_the_server_order_and_read_items_remain_in_all() {
    let list = Notifications {
        notifications: vec![notice("new", false, None), notice("read", true, None)],
        unread_count: 1,
        locale: Default::default(),
    };
    assert_eq!(list.filtered(false).len(), 2);
    assert_eq!(
        list.filtered(true)
            .iter()
            .map(|n| n.id.as_str())
            .collect::<Vec<_>>(),
        vec!["new"]
    );
}

#[test]
fn source_links_are_local_and_upgrade_links_keep_the_old_destination() {
    assert_eq!(
        notice("n", false, Some("/wellness")).source_link(),
        Some(("/wellness", "View"))
    );
    for href in [
        "https://example.test",
        "//example.test",
        "/\\example.test",
        "javascript:alert(1)",
    ] {
        assert_eq!(notice("n", false, Some(href)).source_link(), None);
    }
    let mut upgrade = notice("u", false, Some("/elsewhere"));
    upgrade.metadata = serde_json::json!({"kind": "upgrade_available"});
    assert_eq!(
        upgrade.source_link(),
        Some(("/settings?section=host", "View changes"))
    );
}

#[test]
fn unknown_counts_stay_unknown_until_a_list_has_loaded() {
    assert!(serde_json::from_str::<Notifications>(r#"{"notifications":[]}"#).is_err());
}
