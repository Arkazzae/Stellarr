use super::*;

fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn production(extra: &[(&str, &str)]) -> Result<Settings, SettingError> {
    let mut pairs = vec![
        ("STELLARR_ENVIRONMENT", "Production"),
        ("Rtc__TurnSharedSecret", "a-secret"),
    ];
    pairs.extend_from_slice(extra);
    Settings::load(&env(&pairs))
}

#[test]
fn the_activity_package_limit_is_scoped_to_the_instance() {
    const KEY: &str = "STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB";
    assert_eq!(production(&[]).unwrap().activity_package_limit, 256 << 20);
    for (value, mib) in [("", 256), (" 1 ", 1), ("512", 512), ("768", 768)] {
        assert_eq!(
            production(&[(KEY, value)]).unwrap().activity_package_limit,
            mib << 20
        );
    }
    for value in [
        "0",
        "-1",
        "+1",
        "1.5",
        "769",
        "512MiB",
        "999999999999999999999",
    ] {
        assert!(
            production(&[(KEY, value)])
                .unwrap_err()
                .to_string()
                .contains(KEY)
        );
    }
}

#[test]
fn a_relay_set_up_wrongly_stops_the_start_with_the_message_of_its_setting() {
    for (name, value, said) in [
        (
            "Rtc__TurnPort",
            "0",
            "Rtc:TurnPort must be between 1 and 65535.",
        ),
        (
            "Rtc__TurnPort",
            "65536",
            "Rtc:TurnPort must be between 1 and 65535.",
        ),
        ("Rtc__TurnPort", "abc", "Rtc:TurnPort is not a number."),
        (
            "Rtc__TurnTcpEnabled",
            "maybe",
            "Rtc:TurnTcpEnabled is not true or false.",
        ),
    ] {
        let refused = production(&[(name, value)]).unwrap_err();
        assert_eq!(refused.to_string(), said, "{name}={value}");
    }
    // The TLS port is looked at only while TLS is on.
    assert!(production(&[("Rtc__TurnsPort", "0")]).is_ok());
    assert!(production(&[("Rtc__TurnsPort", "0"), ("Rtc__TurnsEnabled", "true")]).is_err());
}

#[test]
fn an_empty_production_environment_gets_the_documented_defaults() {
    let settings = production(&[]).unwrap();

    assert_eq!(
        settings.listen,
        Listen(vec!["127.0.0.1:5000".parse().unwrap()])
    );
    assert_eq!(settings.data_root, PathBuf::from("data"));
    assert_eq!(settings.database.path, PathBuf::from("data/db/stellarr.db"));
    assert_eq!(settings.database.busy_timeout, Duration::from_secs(30));
    assert_eq!(settings.language, Language::English);
    assert_eq!(settings.rtc.media.control_url, "http://127.0.0.1:5200/");
    assert_eq!(settings.rtc.media.media_port, 49000);
    assert!(settings.operations.trusted_proxies.is_empty());
    assert!(settings.clients.require_identification);
    assert_eq!(
        settings.clients.allowed,
        ["web", "cockpit", "desktop-linux", "mobile-android"]
    );
    assert_eq!(settings.clients.download_path.as_deref(), Some("/"));
    assert_eq!(settings.desktop.minimum_version.as_deref(), Some("0.1.0"));
    assert_eq!(
        settings.desktop.recommended_version.as_deref(),
        Some("0.1.3")
    );
    assert_eq!(settings.rate_limits.login, 10);
    assert_eq!(settings.rate_limits.login_poll, 120);
    assert_eq!(settings.rate_limits.auth_write, 5);
    assert_eq!(settings.rate_limits.security_write, 30);
    assert_eq!(settings.rate_limits.invite_preview, 30);
    assert_eq!(settings.rate_limits.uploads_per_minute, 30);
    assert_eq!(settings.rate_limits.pin_unlock, 5);
    assert_eq!(settings.rate_limits.concurrent_uploads, 4);
    assert_eq!(settings.rate_limits.activity_uploads_per_minute, 60);
    assert_eq!(settings.rate_limits.concurrent_activity_uploads, 4);
}

#[test]
fn an_enabled_relay_requires_its_own_secret_in_production() {
    let enabled = [
        ("STELLARR_ENVIRONMENT", "Production"),
        ("STELLARR_TURN_ENABLED", "true"),
    ];
    let refused = Settings::load(&env(&enabled)).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Rtc:TurnSharedSecret is required outside development. In the container the entrypoint \
         sets it from the secret it keeps in the data volume."
    );
    // Not setting the environment at all is production too.
    assert!(Settings::load(&[]).is_ok());
    // A blank secret is no secret.
    let mut blank = env(&enabled);
    blank.push(("Rtc__TurnSharedSecret".into(), "  ".into()));
    assert!(Settings::load(&blank).is_err());
    assert!(production(&[("STELLARR_TURN_ENABLED", "true")]).is_ok());

    let development = Settings::load(&env(&[("STELLARR_ENVIRONMENT", "Development")])).unwrap();
    assert_eq!(
        development.rtc.turn_shared_secret.as_deref(),
        Some("stellarr-turn-development-secret")
    );
    assert!(Settings::load(&env(&[("STELLARR_ENVIRONMENT", "testing")])).is_ok());
}

#[test]
fn development_runs_on_localhost() {
    let settings = Settings::load(&env(&[("STELLARR_ENVIRONMENT", "Development")])).unwrap();

    assert_eq!(settings.rtc.public_host, "localhost");
}

#[test]
fn the_language_uses_the_configured_catalog_or_english() {
    assert_eq!(
        production(&[("STELLARR_LANGUAGE", "pl")]).unwrap().language,
        Language::Polish
    );
    // A variable a deployment file passes on without filling counts as unset.
    assert_eq!(
        production(&[("STELLARR_LANGUAGE", " ")]).unwrap().language,
        Language::English
    );
    // The raw key set to nothing is the same as English.
    assert_eq!(
        production(&[("Stellarr__Language", "")]).unwrap().language,
        Language::English
    );
    assert_eq!(
        production(&[("STELLARR_LANGUAGE", "qaa-Test")])
            .unwrap()
            .language,
        Language::English
    );
}

#[test]
fn the_database_is_in_the_data_root() {
    let settings = production(&[("STELLARR_DATA_ROOT", "/data/stellarr")]).unwrap();

    assert_eq!(settings.data_root, PathBuf::from("/data/stellarr"));
    assert_eq!(
        settings.database.path,
        PathBuf::from("/data/stellarr/db/stellarr.db")
    );
    assert_eq!(settings.database.busy_timeout, Duration::from_secs(30));
}

#[test]
fn every_environment_keeps_its_database_in_the_data_root() {
    for environment in ["Production", "Development"] {
        let settings = Settings::load(&env(&[
            ("STELLARR_ENVIRONMENT", environment),
            ("Rtc__TurnSharedSecret", "s"),
        ]))
        .unwrap();

        assert!(settings.database.path.ends_with("db/stellarr.db"));
    }
}

#[test]
fn the_listen_address_is_a_socket_address() {
    let listen = |value: &str| Listen::parse(value);

    assert_eq!(
        listen("127.0.0.1:5000").unwrap().0,
        ["127.0.0.1:5000".parse().unwrap()]
    );
    assert_eq!(
        listen("0.0.0.0:80").unwrap().0,
        ["0.0.0.0:80".parse().unwrap()]
    );
    assert_eq!(
        listen("[::1]:5000").unwrap().0,
        ["[::1]:5000".parse().unwrap()]
    );
    assert_eq!(listen("127.0.0.1:1, 127.0.0.1:2").unwrap().0.len(), 2);
    for refused in [
        "http://127.0.0.1:5000",
        "localhost:5000",
        "127.0.0.1",
        "127.0.0.1:99999",
        " , ",
    ] {
        assert!(listen(refused).is_err(), "{refused}");
    }
}

#[test]
fn the_listen_address_and_the_environment_come_from_their_variables() {
    let settings = Settings::load(&env(&[
        ("STELLARR_ENVIRONMENT", "Testing"),
        ("STELLARR_API_LISTEN", "127.0.0.1:0"),
    ]))
    .unwrap();
    assert_eq!(
        settings.listen,
        Listen(vec!["127.0.0.1:0".parse().unwrap()])
    );
    assert!(settings.environment.is_testing());

    let refused = production(&[("STELLARR_API_LISTEN", "nowhere")]).unwrap_err();
    assert!(refused.to_string().contains("STELLARR_API_LISTEN"));
    assert!(
        production(&[("STELLARR_API_LISTEN", "")])
            .unwrap()
            .listen
            .0
            .iter()
            .all(|address| address.port() == 5000)
    );
}

#[test]
fn the_trusted_proxies_come_from_the_variable_and_a_bad_entry_stops_the_start() {
    let settings = production(&[("STELLARR_TRUSTED_PROXIES", "172.18.0.1, 10.0.0.0/8")]).unwrap();
    assert_eq!(settings.operations.trusted_proxies.networks().len(), 2);

    let refused = production(&[("STELLARR_TRUSTED_PROXIES", "0.0.0.0/0")]).unwrap_err();
    assert!(refused.to_string().contains("STELLARR_TRUSTED_PROXIES"));
}

#[test]
fn the_media_server_settings_are_checked() {
    assert_eq!(
        production(&[("Rtc__MediaControlUrl", "http://media:5200")])
            .unwrap()
            .rtc
            .media
            .control_url,
        "http://media:5200/"
    );
    assert_eq!(
        production(&[("Rtc__MediaControlUrl", "ftp://x")])
            .unwrap_err()
            .to_string(),
        "Rtc:MediaControlUrl must be an absolute http or https address."
    );
    assert_eq!(
        production(&[("STELLARR_MEDIA_PORT", "70000")])
            .unwrap_err()
            .to_string(),
        "Rtc:MediaPort must be between 1 and 65535."
    );
    assert_eq!(
        production(&[("STELLARR_MEDIA_PORT", "50000")])
            .unwrap()
            .rtc
            .media
            .media_port,
        50000
    );
}

#[test]
fn clients_listed_by_the_operator_are_admitted_next_to_the_built_in_ones() {
    let settings = production(&[
        ("Clients__Allowed__0", "web"),
        ("Clients__Allowed__1", "kiosk"),
        ("Clients__RequireIdentification", "false"),
        ("Clients__DownloadPath", ""),
    ])
    .unwrap();

    assert!(settings.clients.allowed.contains(&"kiosk".to_string()));
    assert!(
        settings
            .clients
            .allowed
            .contains(&"mobile-android".to_string())
    );
    assert!(!settings.clients.require_identification);
    assert_eq!(settings.clients.download_path, None);
}

#[test]
fn a_permit_limit_is_held_at_one_or_more_and_testing_lifts_the_limits() {
    let low = production(&[("RateLimiting__Login__PermitLimit", "0")]).unwrap();
    assert_eq!(low.rate_limits.login, 1);
    let set = production(&[("RateLimiting__AuthWrite__PermitLimit", "50")]).unwrap();
    assert_eq!(set.rate_limits.auth_write, 50);
    let wide = production(&[("STELLARR_MAX_CONCURRENT_UPLOADS", "500")]).unwrap();
    assert_eq!(wide.rate_limits.concurrent_uploads, 32);
    assert_eq!(wide.rate_limits.concurrent_activity_uploads, 4);
    let apart = production(&[
        ("STELLARR_MAX_CONCURRENT_ACTIVITY_UPLOADS", "0"),
        ("RateLimiting__ActivityUploads__PermitLimit", "7"),
    ])
    .unwrap();
    assert_eq!(apart.rate_limits.concurrent_activity_uploads, 1);
    assert_eq!(apart.rate_limits.activity_uploads_per_minute, 7);
    assert_eq!(apart.rate_limits.uploads_per_minute, 30);

    let testing = Settings::load(&env(&[("STELLARR_ENVIRONMENT", "Testing")])).unwrap();
    assert_eq!(testing.rate_limits.login, 10_000);
    assert_eq!(testing.rate_limits.concurrent_uploads, 100);
    assert_eq!(testing.rate_limits.concurrent_activity_uploads, 100);
}

#[test]
fn the_workers_that_run_are_chosen_in_the_testing_environment_only() {
    let testing = |extra: &[(&str, &str)]| {
        let mut variables = vec![("STELLARR_ENVIRONMENT", "Testing")];
        variables.extend_from_slice(extra);
        Settings::load(&env(&variables)).unwrap().testing_workers
    };
    assert_eq!(testing(&[]), Some(vec![]));
    assert_eq!(
        testing(&[("Testing__Workers", " mail, previews ,")]),
        Some(vec!["mail".to_string(), "previews".to_string()])
    );

    let other = production(&[("Testing__Workers", "mail")]).unwrap();
    assert_eq!(other.testing_workers, None);
}

#[test]
fn the_event_log_is_honoured_in_the_testing_environment_only() {
    let testing = Settings::load(&env(&[
        ("STELLARR_ENVIRONMENT", "Testing"),
        ("Testing__EventLog", "/tmp/events.jsonl"),
    ]))
    .unwrap();
    assert_eq!(testing.event_log, Some(PathBuf::from("/tmp/events.jsonl")));

    let other = production(&[("Testing__EventLog", "/tmp/events.jsonl")]).unwrap();
    assert_eq!(other.event_log, None);
}

#[test]
fn the_test_address_of_the_gif_service_is_honoured_in_the_testing_environment_only() {
    let testing = Settings::load(&env(&[
        ("STELLARR_ENVIRONMENT", "Testing"),
        ("Testing__GiphyUrl", "http://127.0.0.1:9/"),
    ]))
    .unwrap();
    assert_eq!(
        testing.testing_giphy_url.as_deref(),
        Some("http://127.0.0.1:9/")
    );

    let other = production(&[("Testing__GiphyUrl", "http://127.0.0.1:9/")]).unwrap();
    assert_eq!(other.testing_giphy_url, None);
}

#[test]
fn log_levels_become_tracing_directives() {
    let settings = production(&[
        ("Logging__LogLevel__Stellarr.Api.Requests", "Warning"),
        ("Logging__LogLevel__Default", "Debug"),
    ])
    .unwrap();

    let directives = settings.log.directives();
    assert!(directives.starts_with("debug,"), "{directives}");
    assert!(
        directives.contains("Stellarr.Api.Requests=warn"),
        "{directives}"
    );
}

#[test]
fn mail_starts_from_the_environment_and_the_secrets_keep_their_spaces() {
    let by_default = production(&[]).unwrap();
    let on = production(&[
        ("STELLARR_MAIL_ENABLED", "false"),
        ("STELLARR_MAIL_FROM", " noreply@chat.test "),
        ("Mail__FromName", "  "),
        ("STELLARR_SMTP_PASSWORD", " pass with spaces "),
        ("Mail__ResendApiKey", " re_key "),
    ])
    .unwrap();

    assert!(by_default.mail.enabled);
    assert_eq!(by_default.mail.from_name, "Stellarr");
    assert!(!on.mail.enabled);
    assert_eq!(on.mail.from_address, "noreply@chat.test");
    assert_eq!(on.mail.from_name, "");
    assert_eq!(on.secrets.get("Mail:SmtpPassword"), " pass with spaces ");
    assert_eq!(on.secrets.get("Mail:ResendApiKey"), " re_key ");
    assert_eq!(on.secrets.get("Cloudflare:R2:WorkerToken"), "");
}

#[test]
fn a_gif_key_in_the_environment_is_not_read() {
    // The variable that once carried GIPHY's key, and the key it landed on:
    // both GIF keys are set in the panel or with the command line alone.
    let settings = production(&[
        ("STELLARR_GIPHY_API_KEY", "env-giphy"),
        ("Giphy__ApiKey", "env-giphy"),
    ])
    .unwrap();

    assert_eq!(settings.secrets.get("Giphy:ApiKey"), "");
    assert!(!format!("{settings:?}").contains("env-giphy"));
}

#[test]
fn a_secret_is_never_printed_with_the_settings() {
    let settings = production(&[
        ("STELLARR_SMTP_PASSWORD", "hunter2"),
        ("Rtc__MediaControlSecret", "media-hunter3"),
        ("Rtc__TurnSharedSecret", "turn-hunter4"),
    ])
    .unwrap();

    let printed = format!("{settings:?} {:?} {:?}", settings.rtc, settings.rtc.media);
    for secret in ["hunter2", "media-hunter3", "turn-hunter4"] {
        assert!(!printed.contains(secret), "{secret}");
    }
    assert!(printed.contains("control_secret: \"(set)\""));
    assert!(printed.contains("turn_shared_secret: \"(set)\""));
}

#[test]
fn the_canonical_origin_is_reduced_and_a_bad_one_stops_the_start() {
    let settings =
        production(&[("Desktop__CanonicalOrigin", "https://Chat.Example.test:443/")]).unwrap();
    assert_eq!(
        settings.desktop.canonical_origin,
        "https://chat.example.test"
    );
    assert_eq!(production(&[]).unwrap().desktop.canonical_origin, "");

    for bad in [
        "chat.example.test",
        "ftp://chat.example.test",
        "https://u:p@chat.example.test",
        "https://chat.example.test/?next=1",
    ] {
        let refused = production(&[("Desktop__CanonicalOrigin", bad)]).unwrap_err();
        assert!(
            refused
                .to_string()
                .starts_with("Desktop:CanonicalOrigin must be"),
            "{bad}"
        );
    }
}

#[test]
fn the_instance_id_and_the_build_are_read_when_given() {
    let none = production(&[]).unwrap();
    assert_eq!(none.discovery.instance_id, None);
    assert_eq!(none.discovery.build_sha, None);

    let given = production(&[
        (
            "STELLARR_INSTANCE_ID",
            "11111111-2222-4333-8444-555555555555",
        ),
        ("Build__Sha", " abc1234 "),
    ])
    .unwrap();
    assert_eq!(
        given.discovery.instance_id,
        Id::parse("11111111-2222-4333-8444-555555555555")
    );
    assert_eq!(given.discovery.build_sha.as_deref(), Some("abc1234"));

    for spelling in [
        "not-a-uuid",
        "{11111111-2222-4333-8444-555555555555}",
        "11111111222243338444555555555555",
    ] {
        let refused = production(&[("STELLARR_INSTANCE_ID", spelling)]).unwrap_err();
        assert_eq!(refused.to_string(), "Stellarr:InstanceId must be a UUID.");
    }
}

#[test]
fn the_waits_for_the_media_server_are_fixed_outside_the_testing_environment() {
    let waits = [
        ("Testing__MediaCommandTimeoutMs", "300"),
        ("Testing__MediaEventWaitMs", "250"),
        ("Testing__MediaRetryPauseMs", "40"),
    ];

    let production = production(&waits).unwrap().rtc.media.timing;
    assert_eq!(production.command, Duration::from_secs(5));
    assert_eq!(production.connect, Duration::from_secs(2));
    assert_eq!(production.event_wait_ms, 25_000);
    assert_eq!(production.retry_pause, Duration::from_secs(2));

    let mut variables = vec![("STELLARR_ENVIRONMENT", "Testing")];
    variables.extend(waits);
    let testing = Settings::load(&env(&variables)).unwrap().rtc.media.timing;
    assert_eq!(testing.command, Duration::from_millis(300));
    assert_eq!(testing.event_wait_ms, 250);
    assert_eq!(testing.retry_pause, Duration::from_millis(40));
    assert_eq!(testing.connect, Duration::from_secs(2));

    variables.push(("Testing__MediaEventWaitMs", "soon"));
    assert!(Settings::load(&env(&variables)).is_err());
}

#[test]
fn the_timings_of_the_bot_gateway_are_the_contracts_outside_the_testing_environment() {
    let timings = [
        ("Testing__BotPingMs", "200"),
        ("Testing__BotSilenceMs", "450"),
        ("Testing__BotSupersedeGuardMs", "300"),
        ("Testing__BotOfflineGraceMs", "700"),
        ("Testing__BotAuthWindowMs", "900"),
    ];

    let production = production(&timings).unwrap().bot_gateway;
    assert_eq!(production.ping, Duration::from_secs(20));
    assert_eq!(production.silence, Duration::from_secs(45));
    assert_eq!(production.supersede_guard, Duration::from_secs(5));
    assert_eq!(production.offline_grace, Duration::from_secs(30));
    assert_eq!(production.auth_window, Duration::from_secs(60));

    let mut variables = vec![("STELLARR_ENVIRONMENT", "Testing")];
    variables.extend(timings);
    let testing = Settings::load(&env(&variables)).unwrap().bot_gateway;
    assert_eq!(testing.ping, Duration::from_millis(200));
    assert_eq!(testing.silence, Duration::from_millis(450));
    assert_eq!(testing.supersede_guard, Duration::from_millis(300));
    assert_eq!(testing.offline_grace, Duration::from_millis(700));
    assert_eq!(testing.auth_window, Duration::from_millis(900));

    variables.push(("Testing__BotPingMs", "soon"));
    assert!(Settings::load(&env(&variables)).is_err());
}

#[test]
fn the_timings_of_a_bot_that_plays_are_the_contracts_outside_the_testing_environment() {
    let timings = [
        ("Testing__BotVoiceTicketMs", "200"),
        ("Testing__BotVoiceEmptyMs", "300"),
        ("Testing__BotVoiceCallMs", "400"),
        ("Testing__BotOfflineGraceMs", "700"),
    ];

    let production = production(&timings).unwrap().bot_voice;
    assert_eq!(production.ticket, Duration::from_secs(30));
    assert_eq!(production.empty, Duration::from_secs(120));
    assert_eq!(production.call, Duration::from_secs(60));
    assert_eq!(production.worker, Duration::from_secs(30));

    let mut variables = vec![("STELLARR_ENVIRONMENT", "Testing")];
    variables.extend(timings);
    let testing = Settings::load(&env(&variables)).unwrap().bot_voice;
    assert_eq!(testing.ticket, Duration::from_millis(200));
    assert_eq!(testing.empty, Duration::from_millis(300));
    assert_eq!(testing.call, Duration::from_millis(400));
    assert_eq!(testing.worker, Duration::from_millis(700));
}

#[test]
fn the_limits_on_bot_invocations_are_the_contracts_outside_the_testing_environment() {
    let limits = [
        ("Testing__BotInvocationRate", "40"),
        ("Testing__BotPendingPerApplication", "3"),
    ];

    let production = production(&limits).unwrap().bot_dispatch;
    assert_eq!(production.window, Duration::from_secs(15));
    assert_eq!(production.call_window, Duration::from_secs(300));
    assert_eq!(
        (production.rate, production.rate_window),
        (5, Duration::from_secs(10))
    );
    assert_eq!(production.pending_per_installation, 64);
    assert_eq!(production.pending_per_application, 256);
    assert_eq!(production.receipt, Duration::from_secs(300));
    assert_eq!(production.breaker_threshold, 5);
    assert_eq!(production.breaker_pause, Duration::from_secs(60));
    assert_eq!(production.breaker_longest, Duration::from_secs(600));
    assert_eq!(
        (production.message_rate, production.message_window),
        (30, Duration::from_secs(60))
    );
    assert_eq!(
        (
            production.read_rate,
            production.read_window,
            production.read_bytes
        ),
        (600, Duration::from_secs(60), 100 * 1024 * 1024)
    );

    let mut variables = vec![("STELLARR_ENVIRONMENT", "Testing")];
    variables.extend(limits);
    let testing = Settings::load(&env(&variables)).unwrap().bot_dispatch;
    assert_eq!(testing.rate, 40);
    assert_eq!(testing.pending_per_application, 3);
    assert_eq!(testing.pending_per_installation, 64);
    assert_eq!(testing.window, Duration::from_secs(15));

    let timings = [
        ("Testing__BotWindowMs", "1500"),
        ("Testing__BotBreakerThreshold", "2"),
        ("Testing__BotBreakerPauseMs", "400"),
        ("Testing__BotBreakerLongestMs", "900"),
        ("Testing__BotMessageRate", "2"),
        ("Testing__BotMessageWindowMs", "700"),
    ];
    let mut shortened = vec![("STELLARR_ENVIRONMENT", "Testing")];
    shortened.extend(timings);
    let shortened = Settings::load(&env(&shortened)).unwrap().bot_dispatch;
    assert_eq!(shortened.window, Duration::from_millis(1500));
    assert_eq!(shortened.breaker_threshold, 2);
    assert_eq!(shortened.breaker_pause, Duration::from_millis(400));
    assert_eq!(shortened.breaker_longest, Duration::from_millis(900));
    assert_eq!(
        (shortened.message_rate, shortened.message_window),
        (2, Duration::from_millis(700))
    );

    variables.push(("Testing__BotInvocationRate", "many"));
    assert!(Settings::load(&env(&variables)).is_err());
}

fn oidc(extra: &[(&str, &str)]) -> Result<Settings, SettingError> {
    production(extra)
}

#[test]
fn no_provider_is_offered_until_one_is_set_up() {
    assert!(oidc(&[]).unwrap().oidc.providers.is_empty());
    // Off by default, whatever else is set.
    let off = oidc(&[
        ("STELLARR_OIDC_ISSUER", "https://id.test"),
        ("STELLARR_OIDC_CLIENT_ID", "stellarr"),
        ("STELLARR_OIDC_CLIENT_SECRET", "s"),
    ])
    .unwrap();
    assert!(off.oidc.providers.is_empty());
}

#[test]
fn the_original_provider_and_the_named_ones_are_read_in_the_order_of_their_ids() {
    let settings = oidc(&[
        ("STELLARR_OIDC_ENABLED", "true"),
        ("STELLARR_OIDC_ISSUER", "https://id.test/"),
        ("STELLARR_OIDC_CLIENT_ID", "stellarr"),
        ("STELLARR_OIDC_CLIENT_SECRET", " s "),
        ("STELLARR_OIDC_DISPLAY_NAME", "Main"),
        ("Oidc__Providers__work__Authority", "https://work.test"),
        ("Oidc__Providers__work__ClientId", "w"),
        ("Oidc__Providers__work__ClientSecret", "ws"),
        ("Oidc__Providers__work__TrustProviderMfa", "TRUE"),
        ("Oidc__Providers__work__ProviderMfaAmr", "mfa,hwk"),
        ("Oidc__Providers__a1__Authority", "https://a.test"),
        ("Oidc__Providers__a1__ClientId", "a"),
        ("Oidc__Providers__a1__ClientSecret", "as"),
        ("Oidc__Providers__a1__Enabled", "false"),
        ("Oidc__Providers__unfinished__Authority", "https://u.test"),
    ])
    .unwrap();

    let ids: Vec<&str> = settings
        .oidc
        .providers
        .iter()
        .map(|provider| provider.id.as_str())
        .collect();
    assert_eq!(ids, ["default", "work"]);
    let work = settings.oidc.find("work").unwrap();
    assert!(work.settings.trust_provider_mfa);
    assert_eq!(work.callback_path, "/api/auth/oidc/work/callback");
    assert_eq!(settings.oidc.find("default").unwrap().client_secret(), "s");
}

#[test]
fn a_secret_is_read_from_its_file_when_none_is_written() {
    let folder = crate::testing::TempDir::new();
    let file = folder.path().join("secret");
    std::fs::write(&file, "  from-a-file\n").unwrap();
    let settings = oidc(&[
        ("Oidc__Providers__work__Authority", "https://work.test"),
        ("Oidc__Providers__work__ClientId", "w"),
        (
            "Oidc__Providers__work__ClientSecretFile",
            file.to_str().unwrap(),
        ),
    ])
    .unwrap();

    assert_eq!(
        settings.oidc.find("work").unwrap().client_secret(),
        "from-a-file"
    );
}

#[test]
fn a_provider_id_no_route_could_serve_refuses_the_start() {
    for id in ["Work", "login", "default", "-x", "a_b"] {
        let refused = oidc(&[(
            &format!("Oidc__Providers__{id}__Authority"),
            "https://x.test",
        )])
        .unwrap_err()
        .to_string();
        assert!(
            refused.contains("is not a valid provider id"),
            "{id}: {refused}"
        );
    }
}

#[test]
fn a_flag_that_is_not_true_or_false_refuses_the_start() {
    let refused = oidc(&[("Oidc__TrustProviderMfa", "maybe")])
        .unwrap_err()
        .to_string();
    assert!(refused.contains("Oidc:TrustProviderMfa"), "{refused}");
}

#[test]
fn a_provider_missing_a_piece_or_reached_over_http_is_not_set_up() {
    let working = [
        ("Oidc__Enabled", "true"),
        ("Oidc__Authority", "https://identity.test"),
        ("Oidc__ClientId", "stellarr"),
        ("Oidc__ClientSecret", "secret"),
    ];
    assert!(oidc(&working).unwrap().oidc.any_set_up());
    for missing in [
        "Oidc__Enabled",
        "Oidc__Authority",
        "Oidc__ClientId",
        "Oidc__ClientSecret",
    ] {
        let pairs: Vec<_> = working
            .iter()
            .filter(|(key, _)| *key != missing)
            .copied()
            .collect();
        assert!(!oidc(&pairs).unwrap().oidc.any_set_up(), "{missing}");
    }
    for bad in [
        "http://identity.test",
        "identity.test",
        "https://",
        "https://id.test:99999",
        "https://bad host",
        "ftp://id.test",
        "",
    ] {
        let mut pairs = working.to_vec();
        pairs.retain(|(key, _)| *key != "Oidc__Authority");
        pairs.push(("Oidc__Authority", bad));
        assert!(!oidc(&pairs).unwrap().oidc.any_set_up(), "{bad}");
    }
    let found = oidc(&working).unwrap();
    let provider = found.oidc.find("default").unwrap();
    assert_eq!(provider.login_path(), "/api/auth/oidc/login");
    assert_eq!(provider.callback_path, "/api/auth/oidc/callback");
}

#[test]
fn a_provider_id_longer_than_thirty_two_characters_refuses_the_start() {
    let id = "a-very-long-id-that-goes-past-thirty-two-characters";
    let refused = oidc(&[(
        &format!("Oidc__Providers__{id}__Authority"),
        "https://x.test",
    )])
    .unwrap_err();
    assert!(refused.to_string().contains(id), "{refused}");
}

#[test]
fn web_push_defaults_on_and_respects_operator_overrides() {
    let automatic = production(&[("STELLARR_DOMAIN", "chat.test")]).unwrap();
    let on = production(&[
        ("STELLARR_PUSH_ENABLED", "TRUE"),
        ("STELLARR_PUSH_SUBJECT", "mailto:a@chat.test"),
        ("STELLARR_PUSH_PUBLIC_KEY", "pub"),
        ("STELLARR_PUSH_PRIVATE_KEY", "priv"),
    ])
    .unwrap();
    let odd = production(&[("STELLARR_PUSH_ENABLED", "maybe")]).unwrap();

    assert!(automatic.push.enabled);
    assert!(automatic.push.subject.contains("chat.test"));
    assert!(on.push.enabled);
    assert_eq!(on.push.subject, "mailto:a@chat.test");
    assert_eq!(on.push.public_key, "pub");
    assert!(!odd.push.enabled);
    assert!(!format!("{:?}", on.push).contains("priv"));
}

#[test]
fn backups_start_as_the_documentation_promises_and_refuse_values_out_of_range() {
    let settings = production(&[]).unwrap();
    assert!(settings.backups.enabled);
    assert_eq!(settings.backups.interval_hours, 24);
    assert_eq!(settings.backups.retry_minutes, 15);
    assert_eq!(settings.backups.initial_delay_minutes, 5);
    let development = Settings::load(&env(&[("STELLARR_ENVIRONMENT", "Development")])).unwrap();
    assert!(!development.backups.enabled);

    for (name, bad) in [
        ("STELLARR_BACKUP_INTERVAL_HOURS", "0"),
        ("STELLARR_BACKUP_INTERVAL_HOURS", "8761"),
        ("STELLARR_BACKUP_RETRY_MINUTES", "1441"),
        ("STELLARR_BACKUP_INITIAL_DELAY_MINUTES", "-1"),
        ("STELLARR_BACKUP_INITIAL_DELAY_MINUTES", "soon"),
    ] {
        assert!(production(&[(name, bad)]).is_err(), "{name}={bad}");
    }
    let edge = production(&[
        ("STELLARR_BACKUP_INTERVAL_HOURS", "8760"),
        ("STELLARR_BACKUP_INITIAL_DELAY_MINUTES", "0"),
    ])
    .unwrap();
    assert_eq!(edge.backups.interval_hours, 8760);
    assert_eq!(edge.backups.initial_delay_minutes, 0);
}

#[test]
fn an_enabled_offsite_destination_has_to_be_possible_before_the_start() {
    assert!(!production(&[]).unwrap().cloudflare_r2.enabled);
    let enabled = [("STELLARR_CLOUDFLARE_R2_ENABLED", "true")];
    assert!(production(&enabled).is_err());
    let good = [
        ("STELLARR_CLOUDFLARE_R2_ENABLED", "true"),
        (
            "STELLARR_CLOUDFLARE_R2_ENDPOINT",
            "https://account.r2.example",
        ),
        ("STELLARR_CLOUDFLARE_R2_BUCKET", "backups"),
    ];
    let settings = production(&good).unwrap().cloudflare_r2;
    assert_eq!(settings.region, "auto");
    assert_eq!(settings.prefix, "stellarr");
    for (name, bad) in [
        (
            "STELLARR_CLOUDFLARE_R2_ENDPOINT",
            "http://account.r2.example",
        ),
        (
            "STELLARR_CLOUDFLARE_R2_ENDPOINT",
            "https://user@account.r2.example",
        ),
        (
            "STELLARR_CLOUDFLARE_R2_ENDPOINT",
            "https://account.r2.example/?x=1",
        ),
        ("STELLARR_CLOUDFLARE_R2_PREFIX", "a/../b"),
        ("STELLARR_CLOUDFLARE_R2_PREFIX", "/a"),
        ("STELLARR_CLOUDFLARE_R2_MODE", "ftp"),
        ("STELLARR_CLOUDFLARE_R2_BUCKET", " "),
    ] {
        let mut pairs: Vec<_> = good.iter().copied().filter(|(n, _)| *n != name).collect();
        pairs.push((name, bad));
        assert!(production(&pairs).is_err(), "{name}={bad}");
    }
    // A relay needs no bucket.
    let relay = production(&[
        ("STELLARR_CLOUDFLARE_R2_ENABLED", "true"),
        ("STELLARR_CLOUDFLARE_R2_MODE", "worker"),
        ("STELLARR_CLOUDFLARE_R2_ENDPOINT", "https://relay.example"),
    ]);
    assert!(relay.is_ok());
    // The relay is given the key in a header, so its prefix is ASCII; S3
    // takes the same prefix in the path.
    let beyond_ascii = ("STELLARR_CLOUDFLARE_R2_PREFIX", "kopie/żółw");
    let relay = production(&[
        ("STELLARR_CLOUDFLARE_R2_ENABLED", "true"),
        ("STELLARR_CLOUDFLARE_R2_MODE", "worker"),
        ("STELLARR_CLOUDFLARE_R2_ENDPOINT", "https://relay.example"),
        beyond_ascii,
    ]);
    assert!(relay.is_err());
    let s3 = production(&[good.as_slice(), &[beyond_ascii]].concat());
    assert_eq!(s3.unwrap().cloudflare_r2.prefix, "kopie/żółw");
}

#[test]
fn maintenance_limits_are_clamped_to_the_supported_ranges() {
    let settings = production(&[
        ("Maintenance__BatchSize", "5000"),
        ("Maintenance__MessageChangeRetentionDays", "1"),
    ])
    .unwrap()
    .maintenance;
    assert_eq!(settings.batch(), 1000);
    assert_eq!(settings.journal_days(), 7);
    assert!(settings.enabled);
}
