mod common;
use common::sources::Src;
use moss_module_sdk::RouteRequest;
use moss_sports_module::{pictures::allowed, route};
use serde_json::json;

const BADGE: &str = "https://a.espncdn.com/i/teamlogos/nba/500/lal.png";

fn ask(f: &Src, url: &str) -> (u16, serde_json::Value) {
    let response = route(
        f,
        RouteRequest {
            method: "GET".into(),
            path: "/pictures".into(),
            params: Default::default(),
            query: [("url".to_owned(), json!(url))].into_iter().collect(),
            body: json!(null),
        },
    );
    (
        response.status,
        serde_json::to_value(&response).unwrap()["body"].clone(),
    )
}

#[test]
fn only_plain_https_addresses_on_the_espn_picture_hosts_pass() {
    assert!(allowed(BADGE).is_some());
    for refused in [
        "http://a.espncdn.com/x.png",
        "https://a.espncdn.com.evil.test/x.png",
        "https://user:pw@a.espncdn.com/x.png",
        "https://127.0.0.1/x.png",
        "not an address",
        "",
    ] {
        assert!(allowed(refused).is_none(), "{refused}");
    }
    let f = Src::new();
    assert_eq!(ask(&f, "https://news.example.com/x.png").0, 404);
    assert!(f.calls.borrow().is_empty());
}

#[test]
fn a_picture_is_returned_only_when_its_bytes_are_a_known_type() {
    let f = Src::new();
    f.image(BADGE, "iVBORw0KGgoAAAA");
    assert_eq!(ask(&f, BADGE).0, 200);

    // An SVG labelled as a PNG.
    f.image(BADGE, "PHN2ZyB4bWxucz0i");
    assert_eq!(ask(&f, BADGE).0, 502);

    f.fails(BADGE, "status", Some(500));
    assert_eq!(ask(&f, BADGE).0, 502);
}
