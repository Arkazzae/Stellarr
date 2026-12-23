//! An activity on an origin of its own, which an instance with
//! `STELLARR_ACTIVITY_DOMAIN` gives every release: that its files and its
//! workers' come by the launch's cookie, that it reaches the app only
//! through the host page, stays at its origin, starts no service worker,
//! keeps nothing past its helper and has a process of its own beside the
//! instance's page. The package `tests/apart` logs what it finds as `probe
//! <what> <json>`. Needs the engine pack and `STELLARR_API_BIN`.

mod support;

use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use stellarr_engine::wire::Pass;
use stellarr_engine::{FromHelper, Open, ToHelper};
use support::instance::{BELOW, GAMES, Instance, Launch, ORIGIN};
use support::provider::Provider;
use support::{APP_SANDBOX, Run, expect, findings};

/// The page's background, which its stylesheet brings.
const PAGE: [u8; 3] = [0x33, 0x66, 0x99];
const SOON: Duration = Duration::from_secs(30);
/// The page's buttons, from the left.
const AGAIN: i32 = 60;
const FREEZE: i32 = 160;
const LEAVE: i32 = 260;
const AWAY: i32 = 360;
const NEAR: i32 = 460;

/// A launch, let in as the app does it.
struct Own {
    launch: Launch,
    src: String,
    pass: Pass,
}

impl Own {
    fn of(instance: &Instance) -> Own {
        let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/apart");
        let install = instance.install(&package, "apart");
        let launch = instance.launch(&install);
        let (src, name, value) = instance.admit(&launch);
        let pass = Pass { name, value };
        Own { launch, src, pass }
    }
    fn origin(&self) -> &str {
        self.src.strip_suffix("/index.html").unwrap()
    }
    /// A helper that shows the page, once it has painted it.
    fn shown<'a>(&self, instance: &'a Instance, name: &str) -> Run<'a> {
        self.shown_by(instance, name, &instance.switches())
    }
    fn shown_by<'a>(&self, instance: &'a Instance, name: &str, switches: &[String]) -> Run<'a> {
        let mut run = Run::start_apart(name, APP_SANDBOX, switches, self.origin()).unwrap();
        let launch = self.launch.clone();
        run.relay = Some(Box::new(move |body| instance.relay(&launch, body)));
        run.send(ToHelper::Resize {
            width: 640,
            height: 360,
            scale: 1.0,
        });
        run.send(ToHelper::Open(Open {
            origin: ORIGIN.into(),
            src: self.src.clone(),
            pass: Some(Box::new(self.pass.clone())),
            title: "Apart".into(),
            embed_hosts: vec!["chat.test".into(), "example.org".into()],
            locale: "en".into(),
            volume: 1.0,
            dock: true,
            ..Default::default()
        }));
        if run.shows(PAGE, SOON).is_none() {
            panic!("no page: {:?}\n{}", run.said, run.helper_log());
        }
        run
    }
}

/// What the page found last, by name.
fn found(run: &mut Run, what: &str) -> Value {
    let value = expect(run, what, SOON).unwrap_or_else(|| panic!("no {what}: {:?}", run.said));
    serde_json::from_str(&value).unwrap()
}

fn count(run: &Run, what: &str) -> usize {
    findings(run).iter().filter(|(w, _)| w == what).count()
}

/// Presses a button that takes the frame to another server, which would
/// answer: it does not get there.
fn stays(run: &mut Run, button: i32) {
    const OTHER: &str = "https://other.test/";
    run.click(button, 40);
    expect(run, "leaving", SOON).expect("the press did not arrive");
    let held = |e: &FromHelper| match e {
        FromHelper::Refused { what, url } => what == "navigation" && url == OTHER,
        FromHelper::Failed { url, .. } => url == OTHER,
        _ => false,
    };
    assert!(run.hears(SOON, held), "{:?}", run.said);
    run.idle(Duration::from_secs(1));
    let gone = |e: &&FromHelper| match e {
        // What the engine shows for a load it held back has no status, or
        // that of the redirect there.
        FromHelper::Loaded { url, status, .. } => {
            url.starts_with(OTHER) && !matches!(status, 0 | 302)
        }
        FromHelper::Response { url, .. } => url.starts_with(OTHER),
        _ => false,
    };
    assert_eq!(run.said.iter().find(gone), None);
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn an_activity_with_an_origin_of_its_own_runs_by_its_cookie() {
    let instance = Instance::with_domain(GAMES);
    let own = Own::of(&instance);
    let mut run = own.shown(&instance, "apart");
    let run = &mut run;

    // The word its place is known by goes to the default frame alone, and
    // the page learns nothing of the one around it.
    assert_eq!(found(run, "place"), json!([own.origin(), "", ""]));
    assert_eq!(found(run, "style"), "rgb(51, 102, 153)");
    assert_eq!(found(run, "cookie"), "");
    assert_eq!(found(run, "stored"), Value::Null);
    assert_eq!(found(run, "parent"), "SecurityError");
    assert_eq!(found(run, "binding"), json!(["undefined", "undefined"]));

    // The page, a worker and a shared worker each get a file, and at the
    // bridge's path what the server has there, which is nothing.
    for who in ["page", "worker", "shared"] {
        let answers = found(run, who);
        assert_eq!(answers[0], 200, "{who}: {answers}");
        assert_ne!(answers[1], 200, "{who}: {answers}");
    }
    assert_eq!(run.calls("probe-bridge"), 0, "the bridge took a call");
    assert_ne!(found(run, "service"), "registered");
    let service = |e: &FromHelper| matches!(e, FromHelper::Refused { what, url } if what == "service worker" && url.ends_with("/service.js"));
    assert!(run.hears(SOON, service), "{:?}", run.said);

    // The room answered the one that connected as the SDK does, and nobody
    // who has another word.
    let answer = found(run, "answer");
    assert_eq!(answer["status"], 200, "{answer}");
    let embeds = json!([false, ["chat.test", "example.org"]]);
    assert_eq!(answer["embeds"], embeds);
    assert_eq!(count(run, "forged"), 0);
    assert_eq!(run.calls("\"op\":\"open\""), 1);

    // The page loads again by the same cookie and connects as a new frame,
    // without the hold the last one may have had on the dock.
    let frames = |run: &Run| -> Vec<String> {
        let opens = run.said.iter().filter_map(|e| match e {
            FromHelper::Bridge { body, .. } => serde_json::from_str::<Value>(body).ok(),
            _ => None,
        });
        opens
            .filter(|call| call["input"]["op"] == "open")
            .map(|call| call["input"]["frame"].as_str().unwrap().to_owned())
            .collect()
    };
    run.click(AGAIN, 40);
    let end = std::time::Instant::now() + SOON;
    while count(run, "answer") < 2 {
        assert!(std::time::Instant::now() < end, "{:?}", run.said);
        run.idle(Duration::from_millis(50));
    }
    assert_eq!(found(run, "stored"), "yes");
    let frames = frames(run);
    assert_eq!(frames.len(), 2);
    assert_ne!(frames[0], frames[1]);
    assert_eq!(run.calls("\"dock\":\"release\""), 1);

    // Wherever the server sends the frame, it stays with the activity.
    assert!(run.shows(PAGE, SOON).is_some());
    stays(run, AWAY);
    assert!(run.engine.close(support::CLOSE).is_some());

    // What it kept in the browser went with the helper, and the cookie is
    // still good for another.
    let mut run = own.shown(&instance, "apart-again");
    assert_eq!(found(&mut run, "stored"), Value::Null);
    assert_eq!(found(&mut run, "page")[0], 200);
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn an_activity_below_the_instances_name_has_a_process_of_its_own() {
    let instance = Instance::with_domain(BELOW);
    let own = Own::of(&instance);
    let mut run = own.shown(&instance, "apart-below");
    found(&mut run, "answer");
    // While the activity's scripts hold its process, the host page's run.
    run.click(FREEZE, 40);
    expect(&mut run, "frozen", SOON).expect("the press did not arrive");
    run.send(ToHelper::Push {
        body: "(console.log('probe awake true'), {})".into(),
    });
    expect(&mut run, "thawed", SOON).expect("the page did not go on");
    expect(&mut run, "awake", SOON).expect("the host page did not run");
    let order: Vec<String> = findings(&run).into_iter().map(|(what, _)| what).collect();
    let at = |what: &str| order.iter().position(|w| w == what).unwrap();
    assert!(at("awake") < at("thawed"), "one process: {order:?}");
    stays(&mut run, LEAVE);
}

/// The host page may frame the activity in the person's own network, where
/// this instance is, and that opens no other address there: not to that page,
/// and not to an activity which comes from the internet, though its release
/// may connect to a name that leads there.
#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn the_persons_network_opens_for_the_activitys_own_address_alone() {
    let instance = Instance::with_domain(BELOW);
    let own = Own::of(&instance);
    let near = Provider::start("");
    let (rule, spki) = near.at("near.test");
    let mut switches = instance.switches();
    switches[0] = switches[0].replace("MAP * ", &format!("{rule},MAP * "));
    switches[1] = format!("{},{spki}", switches[1]);

    let mut run = own.shown_by(&instance, "apart-near", &switches);
    found(&mut run, "answer");
    let asks = r#"(() => {
        const frame = document.createElement("iframe");
        frame.src = "https://near.test/video";
        document.body.append(frame);
        const said = what => console.log("probe host " + JSON.stringify(what));
        fetch(frame.src).then(() => said("reached"), e => said(e.name));
    })(), {}"#;
    run.send(ToHelper::Push {
        body: format!("({asks})"),
    });
    assert_eq!(found(&mut run, "host"), "TypeError");
    run.idle(Duration::from_secs(2));
    assert!(near.seen().is_empty(), "{:?}", near.seen());
    // The other server is there. A page of that network asks it, as it does
    // in a browser.
    run.click(NEAR, 40);
    assert_eq!(found(&mut run, "near"), "reached");
    assert_eq!(near.seen().len(), 1);
    assert!(run.engine.close(support::CLOSE).is_some());

    let front = &instance.front;
    switches.push(format!(
        "ip-address-space-overrides={}:{}=public",
        front.ip, front.port
    ));
    let mut run = own.shown_by(&instance, "apart-far", &switches);
    found(&mut run, "answer");
    run.click(NEAR, 40);
    assert_eq!(found(&mut run, "near"), "TypeError");
    run.idle(Duration::from_secs(1));
    assert_eq!(near.seen().len(), 1, "{:?}", near.seen());
}
