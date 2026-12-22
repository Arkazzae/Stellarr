//! The menu bar of macOS. The system's own actions go to whoever is in front;
//! the rest are keys, and choosing one presses it in the window in front, so
//! the menu does what the key does there, also in an activity.
use crate::{
    dock,
    language::{Locale, current},
    tr,
};
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, Sel},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags as Held, NSEventType, NSMenu, NSMenuItem, NSWindow,
};
use objc2_foundation::{NSPoint, NSProcessInfo, NSString};
use std::cell::RefCell;

/// Puts the menu bar up, and again in another language after a change.
pub fn sync() {
    thread_local! {
        static SHOWN: RefCell<Option<(Locale, Retained<Keys>)>> = const { RefCell::new(None) };
    }
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    SHOWN.with_borrow_mut(|shown| {
        let locale = current();
        if shown.as_ref().is_some_and(|(is, _)| *is == locale) {
            return;
        }
        // The other window of a call is a window, not a tab of the first.
        NSWindow::setAllowsAutomaticWindowTabbing(false, main);
        let keys = Keys::alloc(main).set_ivars(());
        // SAFETY: NSObject's `init`, on the main thread as the class asks.
        let keys: Retained<Keys> = unsafe { msg_send![super(keys), init] };
        install(main, &keys);
        // An item does not keep its target.
        *shown = Some((locale, keys));
    })
}

fn install(main: MainThreadMarker, keys: &Keys) {
    let app = NSApplication::sharedApplication(main);
    let bar = NSMenu::new(main);
    let group = |title: &str| {
        let item = NSMenuItem::new(main);
        let menu = NSMenu::initWithTitle(NSMenu::alloc(main), &NSString::from_str(title));
        item.setSubmenu(Some(&menu));
        bar.addItem(&item);
        menu
    };
    let line = |menu: &NSMenu| menu.addItem(&NSMenuItem::separatorItem(main));
    let item = |menu: &NSMenu, title: &str, action: Option<Sel>, key: &str, held: Held| {
        // SAFETY: the action is one of the system's or of `Keys`; both take
        // the item as their sender.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(main),
                &NSString::from_str(title),
                action,
                &NSString::from_str(key),
            )
        };
        item.setKeyEquivalentModifierMask(held);
        menu.addItem(&item);
        item
    };
    let system = |menu: &NSMenu, title, action, key| {
        item(menu, title, Some(action), key, Held::Command);
    };
    // `code` is the key's place on the keyboard, which a page in an activity
    // is told with it.
    let press = |menu: &NSMenu, title, key, held, code| {
        let item = item(menu, title, Some(sel!(press:)), key, held);
        item.setTag(code);
        // SAFETY: `sync` keeps the target as long as the menu is up.
        unsafe { item.setTarget(Some(keys)) };
    };

    // The system calls the first menu what it calls the app.
    let menu = group("Stellarr");
    let about = tr!("O Stellarr", "About Stellarr", "Über Stellarr");
    system(&menu, about, sel!(orderFrontStandardAboutPanel:), "");
    line(&menu);
    let services = tr!("Usługi", "Services", "Dienste");
    let of = NSMenu::initWithTitle(NSMenu::alloc(main), &NSString::from_str(services));
    item(&menu, services, None, "", Held::Command).setSubmenu(Some(&of));
    app.setServicesMenu(Some(&of));
    line(&menu);
    let hide = tr!("Ukryj Stellarr", "Hide Stellarr", "Stellarr ausblenden");
    system(&menu, hide, sel!(hide:), "h");
    let others = tr!("Ukryj pozostałe", "Hide Others", "Andere ausblenden");
    let held = Held::Command | Held::Option;
    item(&menu, others, Some(sel!(hideOtherApplications:)), "h", held);
    let all = tr!("Pokaż wszystkie", "Show All", "Alle einblenden");
    system(&menu, all, sel!(unhideAllApplications:), "");
    line(&menu);
    let quit = tr!("Zakończ Stellarr", "Quit Stellarr", "Stellarr beenden");
    system(&menu, quit, sel!(terminate:), "q");

    let menu = group(tr!("Edycja", "Edit", "Bearbeiten"));
    let (one, two) = (Held::Command, Held::Command | Held::Shift);
    press(&menu, tr!("Cofnij", "Undo", "Widerrufen"), "z", one, 6);
    press(&menu, tr!("Ponów", "Redo", "Wiederholen"), "z", two, 6);
    line(&menu);
    press(&menu, tr!("Wytnij", "Cut", "Ausschneiden"), "x", one, 7);
    press(&menu, tr!("Kopiuj", "Copy", "Kopieren"), "c", one, 8);
    press(&menu, tr!("Wklej", "Paste", "Einfügen"), "v", one, 9);
    let every = tr!("Zaznacz wszystko", "Select All", "Alles auswählen");
    press(&menu, every, "a", one, 0);
    line(&menu);
    press(&menu, tr!("Znajdź…", "Find…", "Suchen …"), "f", one, 3);
    let emoji = tr!("Emoji i symbole", "Emoji & Symbols", "Emoji & Symbole");
    let action = Some(sel!(orderFrontCharacterPalette:));
    item(&menu, emoji, action, " ", Held::Command | Held::Control);

    let menu = group(tr!("Widok", "View", "Darstellung"));
    let actual = tr!("Rzeczywista wielkość", "Actual Size", "Originalgröße");
    press(&menu, actual, "0", one, 29);
    press(
        &menu,
        tr!("Powiększ", "Zoom In", "Vergrößern"),
        "+",
        one,
        24,
    );
    press(
        &menu,
        tr!("Pomniejsz", "Zoom Out", "Verkleinern"),
        "-",
        one,
        27,
    );
    line(&menu);
    // The system turns the title over while the window fills the screen.
    let full = tr!("Pełny ekran", "Enter Full Screen", "Vollbildmodus");
    let held = Held::Command | Held::Control;
    item(&menu, full, Some(sel!(toggleFullScreen:)), "f", held);

    let menu = group(tr!("Okno", "Window", "Fenster"));
    let close = tr!("Zamknij okno", "Close Window", "Fenster schließen");
    system(&menu, close, sel!(performClose:), "w");
    let small = tr!("Minimalizuj", "Minimize", "Im Dock ablegen");
    system(&menu, small, sel!(performMiniaturize:), "m");
    system(
        &menu,
        tr!("Zmień wielkość", "Zoom", "Zoomen"),
        sel!(performZoom:),
        "",
    );
    line(&menu);
    // The system lists the windows that are up; this one also comes back
    // after it was closed.
    let main_window = tr!("Główne okno", "Main Window", "Hauptfenster");
    let action = Some(sel!(front:));
    let main_window = item(&menu, main_window, action, "", Held::Command);
    // SAFETY: as above.
    unsafe { main_window.setTarget(Some(keys)) };
    line(&menu);
    let front = tr!(
        "Umieść wszystko na wierzchu",
        "Bring All to Front",
        "Alle nach vorne bringen"
    );
    system(&menu, front, sel!(arrangeInFront:), "");
    app.setWindowsMenu(Some(&menu));
    app.setMainMenu(Some(&bar));
}

define_class!(
    // SAFETY: NSObject asks nothing of a subclass, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "StellarrMenuKeys"]
    struct Keys;

    // SAFETY: NSObjectProtocol asks for nothing.
    unsafe impl NSObjectProtocol for Keys {}

    impl Keys {
        // SAFETY: an action takes its sender, here always a menu item.
        #[unsafe(method(press:))]
        fn press(&self, item: &NSMenuItem) {
            press(self.mtm(), item);
        }

        // SAFETY: as above.
        #[unsafe(method(front:))]
        fn front(&self, _: &NSMenuItem) {
            dock::tell(dock::Told::Front)
        }

        // SAFETY: NSMenuItemValidation's method, with its signature. A key
        // needs a window to be pressed in.
        #[unsafe(method(validateMenuItem:))]
        fn holds(&self, item: &NSMenuItem) -> bool {
            item.action() != Some(sel!(press:))
                || NSApplication::sharedApplication(self.mtm())
                    .keyWindow()
                    .is_some()
        }
    }
);

/// The system's action for an edit's key.
fn standard(key: &str, shift: bool) -> Option<Sel> {
    Some(match (key, shift) {
        ("z", false) => sel!(undo:),
        ("z", true) => sel!(redo:),
        ("x", _) => sel!(cut:),
        ("c", _) => sel!(copy:),
        ("v", _) => sel!(paste:),
        ("a", _) => sel!(selectAll:),
        _ => return None,
    })
}

fn press(main: MainThreadMarker, item: &NSMenuItem) {
    let app = NSApplication::sharedApplication(main);
    let Some(window) = app.keyWindow() else {
        return;
    };
    let Some(field) = window.firstResponder() else {
        return;
    };
    let (key, held) = (item.keyEquivalent(), item.keyEquivalentModifierMask());
    let shift = held.contains(Held::Shift);
    // A field of the system's own, as in its window for files, takes the
    // action. The app's windows take keys.
    if let Some(action) = standard(&key.to_string(), shift)
        && field.respondsToSelector(action)
    {
        // SAFETY: the field answers to this action, which takes its sender.
        unsafe { app.sendAction_to_from(action, Some(&field), Some(item)) };
        return;
    }
    // From the keyboard the press itself goes on, as it came.
    if let Some(event) = app.currentEvent()
        && event.r#type() == NSEventType::KeyDown
        && event.modifierFlags().contains(Held::Command)
    {
        field.keyDown(&event);
        return;
    }
    let typed = match shift {
        true => NSString::from_str(&key.to_string().to_uppercase()),
        false => key,
    };
    let event = |kind, held, typed: &NSString| {
        NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind,
            NSPoint::new(0., 0.),
            held,
            NSProcessInfo::processInfo().systemUptime(),
            window.windowNumber(),
            None,
            typed,
            typed,
            false,
            if held.is_empty() { 0 } else { item.tag() as u16 },
        )
    };
    if let Some(down) = event(NSEventType::KeyDown, held, &typed) {
        field.keyDown(&down);
    }
    if let Some(up) = event(NSEventType::KeyUp, held, &typed) {
        field.keyUp(&up);
    }
    // The pointer chose it: no key is held any more.
    if let Some(none) = event(NSEventType::FlagsChanged, Held::empty(), &NSString::new()) {
        field.flagsChanged(&none);
    }
}
