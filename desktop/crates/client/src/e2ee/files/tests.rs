use super::*;
#[test]
fn only_what_is_drawn_or_played_here_keeps_its_type() {
    assert_eq!(shown(" Image/PNG ; q=1"), "image/png");
    assert_eq!(shown("video/x-m4v"), "video/mp4");
    for other in ["image/svg+xml", "text/html", "image/pngx", ""] {
        assert_eq!(shown(other), "application/octet-stream", "{other}");
    }
}
#[test]
fn a_file_too_large_to_be_checked_whole_says_so() {
    let found = |size| Found {
        name: "film.mp4".into(),
        mime: "video/mp4".into(),
        sealed: Sealed::new("0f0e-1", size, "", ""),
    };
    assert!(found(LIMIT).savable().is_ok());
    assert_eq!(found(LIMIT + 1).savable().err(), Some(TOO_LARGE));
}
#[test]
fn encrypted_transfers_override_short_api_deadline() {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap();
    let url = "http://127.0.0.1/";
    for req in [client.get(url), client.post(url)] {
        let request = transfer(req).build().unwrap();
        assert_eq!(
            request.timeout().copied(),
            Some(std::time::Duration::from_secs(600))
        );
    }
}
