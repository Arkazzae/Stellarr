use super::*;

#[test]
fn strength_matches_the_web_rules() {
    assert_eq!(strength("", "alex"), (0, None));
    assert_eq!(strength("short", ""), (0, Some(Hint::Short)));
    assert_eq!(strength("Hasło123!", ""), (1, Some(Hint::Guessable)));
    assert_eq!(strength("xxalex.mxx", "Alex.M"), (1, Some(Hint::Guessable)));
    assert_eq!(strength("abababab", ""), (1, Some(Hint::Guessable)));
    assert_eq!(strength("kotek-mruczy", ""), (2, None));
    assert_eq!(strength("Kot-zielony7", ""), (2, None));
    assert_eq!(strength("kotek mruczy w oknie", ""), (3, None));
    assert_eq!(strength("Kot-zielony7a", ""), (3, None));
    assert_eq!(strength("kotmruczy", ""), (1, Some(Hint::Length)));
    // Eight UTF-16 units: one astral emoji counts twice like in the browser.
    assert_eq!(strength("🦀🦀🦀🦀", "").0, 1);
}

#[test]
fn usernames_follow_the_display_name_like_web() {
    assert_eq!(suggest_username("  Łukasz  Żółć "), "lukasz.zolc");
    assert_eq!(suggest_username("Zoë -- O'Neil"), "zoe.oneil");
    assert_eq!(suggest_username("' abc"), "abc");
    assert_eq!(suggest_username("..Ana__Maria.."), "ana_maria");
    assert_eq!(suggest_username(&"a".repeat(40)).len(), 32);
    assert!(valid_username("ana.maria") && valid_username("Żaneta"));
    assert!(!valid_username("ab") && !valid_username("ana maria"));
    assert!(reserved_username("Everyone") && reserved_username("obecni"));
    assert!(valid_email("a@b") && !valid_email("a b@c") && !valid_email("@b"));
    assert!(password_length("12345678") && !password_length(&"x".repeat(257)));
}

#[test]
fn invite_codes_come_from_links_or_bare_codes() {
    let code = |s: &str| invite_code(s);
    assert_eq!(
        code("https://chat.example/invite/Ab_9-x"),
        Some("Ab_9-x".into())
    );
    assert_eq!(
        code(" https://chat.example/invite/abc/?ref=1 "),
        Some("abc".into())
    );
    assert_eq!(code("invite/abc#x"), Some("abc".into()));
    assert_eq!(code("abc123"), Some("abc123".into()));
    assert_eq!(code("https://chat.example/x"), None);
    assert_eq!(code("abc def"), None);
    assert_eq!(code(&"a".repeat(129)), None);
    assert_eq!(digits("12 34-5a6789", 6), "123456");
    assert_eq!(channel(" Ogólny "), "ogólny");
    assert!(valid_channel("ogólny") && !valid_channel("a_b") && !valid_channel("a b"));
    assert!(!valid_channel(""));
    assert_eq!(
        local_invite("http://localhost:8080/invite/Ab-1").as_deref(),
        Some("Ab-1")
    );
    assert_eq!(
        local_invite("http://127.0.0.1/invite/x").as_deref(),
        Some("x")
    );
    assert_eq!(
        local_invite("http://[::1]:80/invite/x").as_deref(),
        Some("x")
    );
    assert_eq!(local_invite("https://chat.example.org/invite/x"), None);
}
