//! AppKit status item and notifications; launchd starts this particular app data folder.
use super::identity::{install_id, Action};
use objc2::ffi;
use objc2::runtime::{AnyClass, AnyObject, Sel};
use objc2::{msg_send, sel};
use objc2_foundation::NSString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};

static EVENTS: Mutex<Option<Box<dyn Fn(Action) + Send>>> = Mutex::new(None);
/// The menu bar's own items. Kept apart from `EVENTS`, which lives only as long as the tray.
static MENU: Mutex<Option<Box<dyn Fn(MenuAction) + Send>>> = Mutex::new(None);
static REGISTER: Once = Once::new();
static DELEGATE: Once = Once::new();
/// The data folder that clicked alerts hand their page request to.
/// Key of the clicked alert inside the launch notification's information.
const LAUNCH_ALERT_KEY: &str = "NSApplicationLaunchUserNotificationKey";

static CLICK_DATA: Mutex<Option<PathBuf>> = Mutex::new(None);
const SERVER_KEY: &str = "moss-server";
const PATH_KEY: &str = "moss-path";

unsafe extern "C-unwind" fn activate(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    if let Ok(events) = EVENTS.lock() {
        if let Some(events) = events.as_ref() {
            events(Action::Reveal);
        }
    }
}
unsafe extern "C-unwind" fn settings(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    if let Ok(events) = EVENTS.lock() {
        if let Some(events) = events.as_ref() {
            events(Action::Settings);
        }
    }
}

unsafe extern "C-unwind" fn stop(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    if let Ok(events) = EVENTS.lock() {
        if let Some(events) = events.as_ref() {
            events(Action::Stop);
        }
    }
}
unsafe extern "C-unwind" fn check_updates(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    if let Ok(events) = EVENTS.lock() {
        if let Some(events) = events.as_ref() {
            events(Action::CheckUpdates);
        }
    }
}
unsafe extern "C-unwind" fn quit(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    if let Ok(events) = EVENTS.lock() {
        if let Some(events) = events.as_ref() {
            events(Action::Quit);
        }
    }
}
fn menu_action(action: MenuAction) {
    if let Ok(menu) = MENU.lock() {
        if let Some(menu) = menu.as_ref() {
            menu(action);
        }
    }
}
unsafe extern "C-unwind" fn menu_quit(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    menu_action(MenuAction::Quit);
}
unsafe extern "C-unwind" fn menu_settings(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    menu_action(MenuAction::Settings);
}
unsafe extern "C-unwind" fn update(_: *mut AnyObject, _: Sel, menu: *mut AnyObject) {
    let status = super::server_status();
    let label = status
        .as_ref()
        .map(|s| s.1.as_str())
        .unwrap_or("No local server");
    let entry: *mut AnyObject = msg_send![menu, itemAtIndex: 1isize];
    let _: () = msg_send![entry, setTitle: &*NSString::from_str(label)];
    let stop: *mut AnyObject = msg_send![menu, itemAtIndex: 2isize];
    let enabled = status.is_some_and(|s| s.2);
    let _: () = msg_send![stop, setEnabled: enabled];
}

pub struct Tray {
    item: *mut AnyObject,
    target: *mut AnyObject,
    menu: *mut AnyObject,
}
impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: these objects were retained on the main event thread by tray().
        unsafe {
            let bar: *mut AnyObject =
                msg_send![AnyClass::get(c"NSStatusBar").unwrap(), systemStatusBar];
            let _: () = msg_send![bar, removeStatusItem: self.item];
            let _: () = msg_send![self.item, release];
            let _: () = msg_send![self.menu, release];
            let _: () = msg_send![self.target, release];
        }
        if let Ok(mut events) = EVENTS.lock() {
            *events = None;
        }
    }
}

/// Registers the Objective-C class whose methods forward menu clicks to `EVENTS`.
///
/// # Safety
/// Call on tao's main thread. Each registered selector has the exact v@:@ signature.
unsafe fn register_actions() {
    REGISTER.call_once(|| {
        let base = AnyClass::get(c"NSObject").unwrap();
        let class =
            ffi::objc_allocateClassPair(base as *const AnyClass, c"MossDesktopActions".as_ptr(), 0);
        if !class.is_null() {
            for (selector, callback) in [
                (
                    sel!(reveal:),
                    activate as unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject),
                ),
                (sel!(settings:), settings),
                (sel!(stop:), stop),
                (sel!(checkUpdates:), check_updates),
                (sel!(quit:), quit),
                (sel!(menuQuit:), menu_quit),
                (sel!(menuSettings:), menu_settings),
                (sel!(menuNeedsUpdate:), update),
            ] {
                let implementation = std::mem::transmute::<
                    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject),
                    unsafe extern "C-unwind" fn(),
                >(callback);
                ffi::class_addMethod(class, selector, implementation, c"v@:@".as_ptr());
            }
            ffi::objc_registerClassPair(class);
        }
    });
}

pub fn tray(action: impl Fn(Action) + Send + 'static) -> Option<Tray> {
    // SAFETY: called on tao's main thread after creating the NSApplication. Registered
    // selectors have the exact Objective-C v@:@ signature; targets outlive their menus.
    unsafe {
        register_actions();
        let actions = AnyClass::get(c"MossDesktopActions")?;
        let target: *mut AnyObject = msg_send![actions, new];
        let bar: *mut AnyObject = msg_send![AnyClass::get(c"NSStatusBar")?, systemStatusBar];
        let item: *mut AnyObject = msg_send![bar, statusItemWithLength: -1.0f64];
        if item.is_null() {
            let _: () = msg_send![target, release];
            return None;
        }
        let _: *mut AnyObject = msg_send![item, retain];
        let button: *mut AnyObject = msg_send![item, button];
        let _: () = msg_send![button, setTitle: &*NSString::from_str("M")];
        let _: () = msg_send![button, setToolTip: &*NSString::from_str("Moss")];
        let menu: *mut AnyObject = msg_send![AnyClass::get(c"NSMenu")?, new];
        for (title, action) in [
            ("Open Moss", sel!(reveal:)),
            ("No local server", sel!(nullAction:)),
            ("Stop server", sel!(stop:)),
            ("Check for updates", sel!(checkUpdates:)),
            ("Desktop settings", sel!(settings:)),
            ("Quit app", sel!(quit:)),
        ] {
            let entry: *mut AnyObject = msg_send![menu, addItemWithTitle: &*NSString::from_str(title), action: action, keyEquivalent: &*NSString::from_str("")];
            let _: () = msg_send![entry, setTarget: target];
        }
        let _: () = msg_send![menu, setAutoenablesItems: false];
        let status: *mut AnyObject = msg_send![menu, itemAtIndex: 1isize];
        let _: () = msg_send![status, setEnabled: false];
        let _: () = msg_send![menu, setDelegate: target];
        let _: () = msg_send![item, setMenu: menu];
        *EVENTS.lock().ok()? = Some(Box::new(action));
        Some(Tray { item, target, menu })
    }
}

/// Command, Shift, Option and Control bits of `NSEventModifierFlags`.
const COMMAND: usize = 1 << 20;
const SHIFT: usize = 1 << 17;
const OPTION: usize = 1 << 19;
const CONTROL: usize = 1 << 18;

/// What a menu bar item asks the app to do. Every other item goes straight to AppKit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Quit,
    Settings,
}

/// The menu bar's app, Edit, View and Window menus.
///
/// AppKit delivers Command-key shortcuts (paste, copy, close, minimize, quit) only through menu
/// items that carry them. Without an Edit menu, Cmd+V never reaches the page. Items with no
/// target go to the focused web view, its window or the application.
pub fn app_menu(action: impl Fn(MenuAction) + Send + 'static) {
    static INSTALL: Once = Once::new();
    if let Ok(mut slot) = MENU.lock() {
        *slot = Some(Box::new(action));
    }
    // SAFETY: called on tao's main thread after creating the NSApplication. The menu target
    // is never released, because a menu item does not retain its target and the menu bar
    // lives as long as the app.
    INSTALL.call_once(|| unsafe {
        let Some(app_class) = AnyClass::get(c"NSApplication") else {
            return;
        };
        let Some((bar, window)) = menu_bar() else {
            return;
        };
        // Window tabs would add tab items to the View menu. Moss has one window.
        if let Some(window_class) = AnyClass::get(c"NSWindow") {
            let _: () = msg_send![window_class, setAllowsAutomaticWindowTabbing: false];
        }
        let app_object: *mut AnyObject = msg_send![app_class, sharedApplication];
        let _: () = msg_send![app_object, setMainMenu: bar];
        let _: () = msg_send![app_object, setWindowsMenu: window];
        let _: () = msg_send![bar, release];
    });
}

/// Builds the menu bar and returns it with its Window menu. The caller owns the bar.
///
/// # Safety
/// Call on the main thread, or in a test that touches no window.
unsafe fn menu_bar() -> Option<(*mut AnyObject, *mut AnyObject)> {
    register_actions();
    let menu_class = AnyClass::get(c"NSMenu")?;
    let item_class = AnyClass::get(c"NSMenuItem")?;
    let actions = AnyClass::get(c"MossDesktopActions")?;
    let target: *mut AnyObject = msg_send![actions, new];
    let add = |menu: *mut AnyObject, title: &str, action: Sel, key: &str, mask: usize| {
        let entry: *mut AnyObject = msg_send![menu, addItemWithTitle: &*NSString::from_str(title), action: action, keyEquivalent: &*NSString::from_str(key)];
        let _: () = msg_send![entry, setKeyEquivalentModifierMask: mask];
        entry
    };
    let own = |menu: *mut AnyObject, title: &str, action: Sel, key: &str, mask: usize| {
        let entry = add(menu, title, action, key, mask);
        let _: () = msg_send![entry, setTarget: target];
    };
    let separator = |menu: *mut AnyObject| {
        let line: *mut AnyObject = msg_send![item_class, separatorItem];
        let _: () = msg_send![menu, addItem: line];
    };
    let submenu = |bar: *mut AnyObject, title: &str| {
        let name = NSString::from_str(title);
        let menu: *mut AnyObject = msg_send![menu_class, new];
        let _: () = msg_send![menu, setTitle: &*name];
        let holder: *mut AnyObject = msg_send![bar, addItemWithTitle: &*name, action: None::<Sel>, keyEquivalent: &*NSString::from_str("")];
        let _: () = msg_send![holder, setSubmenu: menu];
        let _: () = msg_send![menu, release];
        menu
    };

    let bar: *mut AnyObject = msg_send![menu_class, new];
    // AppKit titles the first menu with the app's name.
    let app = submenu(bar, "Moss");
    add(
        app,
        "About Moss",
        sel!(orderFrontStandardAboutPanel:),
        "",
        0,
    );
    separator(app);
    own(app, "Settings\u{2026}", sel!(menuSettings:), ",", COMMAND);
    separator(app);
    add(app, "Hide Moss", sel!(hide:), "h", COMMAND);
    add(
        app,
        "Hide Others",
        sel!(hideOtherApplications:),
        "h",
        COMMAND | OPTION,
    );
    add(app, "Show All", sel!(unhideAllApplications:), "", 0);
    separator(app);
    own(app, "Quit Moss", sel!(menuQuit:), "q", COMMAND);

    let edit = submenu(bar, "Edit");
    add(edit, "Undo", sel!(undo:), "z", COMMAND);
    add(edit, "Redo", sel!(redo:), "z", COMMAND | SHIFT);
    separator(edit);
    add(edit, "Cut", sel!(cut:), "x", COMMAND);
    add(edit, "Copy", sel!(copy:), "c", COMMAND);
    add(edit, "Paste", sel!(paste:), "v", COMMAND);
    add(
        edit,
        "Paste and Match Style",
        sel!(pasteAsPlainText:),
        "v",
        COMMAND | OPTION | SHIFT,
    );
    add(edit, "Delete", sel!(delete:), "", 0);
    add(edit, "Select All", sel!(selectAll:), "a", COMMAND);

    let view = submenu(bar, "View");
    add(
        view,
        "Enter Full Screen",
        sel!(toggleFullScreen:),
        "f",
        COMMAND | CONTROL,
    );

    let window = submenu(bar, "Window");
    add(window, "Minimize", sel!(performMiniaturize:), "m", COMMAND);
    add(window, "Zoom", sel!(performZoom:), "", 0);
    separator(window);
    add(window, "Close", sel!(performClose:), "w", COMMAND);
    separator(window);
    add(window, "Bring All to Front", sel!(arrangeInFront:), "", 0);
    Some((bar, window))
}

pub fn notify(title: &str, body: &str) -> Result<(), String> {
    deliver(title, body, None)
}

/// Shows an alert that opens `path` on the saved server when the user clicks it. The click
/// arrives in this process, so the notifier must be the process that showed the alert.
pub fn notify_link(
    data: &Path,
    server: &str,
    path: &str,
    title: &str,
    body: &str,
) -> Result<(), String> {
    if !crate::link::valid_path(path) {
        return notify(title, body);
    }
    *CLICK_DATA.lock().unwrap_or_else(|e| e.into_inner()) = Some(data.to_owned());
    deliver(title, body, Some((server, path)))
}

/// Turns a clicked alert's stored server and page into the request the window app reads.
fn route_click(data: &Path, server: Option<String>, path: Option<String>) {
    let (Some(server), Some(path)) = (server, path) else {
        return;
    };
    let request = crate::link::Request {
        server: Some(server),
        path: Some(path),
    };
    if let Err(e) = crate::link::open(data, &request) {
        eprintln!("moss-app notifier: {e}");
    }
}

unsafe fn string_value(dictionary: *mut AnyObject, key: &str) -> Option<String> {
    let value: *mut AnyObject = msg_send![dictionary, objectForKey: &*NSString::from_str(key)];
    if value.is_null() {
        return None;
    }
    let bytes: *const std::ffi::c_char = msg_send![value, UTF8String];
    if bytes.is_null() {
        return None;
    }
    Some(
        std::ffi::CStr::from_ptr(bytes)
            .to_string_lossy()
            .into_owned(),
    )
}

unsafe extern "C-unwind" fn did_activate(
    _: *mut AnyObject,
    _: Sel,
    _center: *mut AnyObject,
    notification: *mut AnyObject,
) {
    let info: *mut AnyObject = msg_send![notification, userInfo];
    if info.is_null() {
        return;
    }
    let data = CLICK_DATA.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(data) = data {
        route_click(
            &data,
            string_value(info, SERVER_KEY),
            string_value(info, PATH_KEY),
        );
    }
}

/// When a click launches the notifier because none was running, the system hands over the
/// clicked alert in the launch notification instead of calling the delegate.
unsafe extern "C-unwind" fn did_finish_launching(
    _: *mut AnyObject,
    _: Sel,
    launch: *mut AnyObject,
) {
    if launch.is_null() {
        return;
    }
    let info: *mut AnyObject = msg_send![launch, userInfo];
    if info.is_null() {
        return;
    }
    let alert: *mut AnyObject =
        msg_send![info, objectForKey: &*NSString::from_str(LAUNCH_ALERT_KEY)];
    if alert.is_null() {
        return;
    }
    let clicked: *mut AnyObject = msg_send![alert, userInfo];
    if clicked.is_null() {
        return;
    }
    let data = CLICK_DATA.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(data) = data {
        route_click(
            &data,
            string_value(clicked, SERVER_KEY),
            string_value(clicked, PATH_KEY),
        );
    }
}

/// Alerts show even while the app is frontmost.
unsafe extern "C-unwind" fn should_present(
    _: *mut AnyObject,
    _: Sel,
    _center: *mut AnyObject,
    _notification: *mut AnyObject,
) -> i8 {
    1
}

/// Registers the delegate class once and returns a new instance that is never released: the
/// notification center keeps only a weak reference to its delegate.
unsafe fn delegate() -> Option<*mut AnyObject> {
    DELEGATE.call_once(|| {
        let base = AnyClass::get(c"NSObject").unwrap();
        let class = ffi::objc_allocateClassPair(
            base as *const AnyClass,
            c"MossNotificationDelegate".as_ptr(),
            0,
        );
        if class.is_null() {
            return;
        }
        let activate = std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject),
            unsafe extern "C-unwind" fn(),
        >(did_activate);
        let present = std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject) -> i8,
            unsafe extern "C-unwind" fn(),
        >(should_present);
        ffi::class_addMethod(
            class,
            sel!(userNotificationCenter:didActivateNotification:),
            activate,
            c"v@:@@".as_ptr(),
        );
        let launched = std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject),
            unsafe extern "C-unwind" fn(),
        >(did_finish_launching);
        ffi::class_addMethod(
            class,
            sel!(applicationDidFinishLaunching:),
            launched,
            c"v@:@".as_ptr(),
        );
        ffi::class_addMethod(
            class,
            sel!(userNotificationCenter:shouldPresentNotification:),
            present,
            c"c@:@@".as_ptr(),
        );
        ffi::objc_registerClassPair(class);
    });
    let class = AnyClass::get(c"MossNotificationDelegate")?;
    let instance: *mut AnyObject = msg_send![class, new];
    (!instance.is_null()).then_some(instance)
}

/// Makes this process the notification center's delegate, so clicks on its alerts reach it.
pub fn listen_for_clicks(data: &Path) {
    *CLICK_DATA.lock().unwrap_or_else(|e| e.into_inner()) = Some(data.to_owned());
    // SAFETY: the center and delegate are Objective-C objects used on the calling thread.
    unsafe {
        let Some(class) = AnyClass::get(c"NSUserNotificationCenter") else {
            return;
        };
        let center: *mut AnyObject = msg_send![class, defaultUserNotificationCenter];
        if center.is_null() {
            return;
        }
        if let Some(delegate) = delegate() {
            let _: () = msg_send![center, setDelegate: delegate];
            // A cold start from a click arrives as a launch notification, not a delegate call.
            if let Some(notifications) = AnyClass::get(c"NSNotificationCenter") {
                let shared: *mut AnyObject = msg_send![notifications, defaultCenter];
                let name = NSString::from_str("NSApplicationDidFinishLaunchingNotification");
                let none: *mut AnyObject = std::ptr::null_mut();
                let _: () = msg_send![shared, addObserver: delegate, selector: sel!(applicationDidFinishLaunching:), name: &*name, object: none];
            }
        }
    }
}

/// Lets the main run loop deliver clicks while the notifier waits for its next round.
pub fn pause(duration: std::time::Duration) {
    // SAFETY: Foundation classes, called on the thread that owns this run loop.
    unsafe {
        let (Some(date), Some(run_loop)) = (AnyClass::get(c"NSDate"), AnyClass::get(c"NSRunLoop"))
        else {
            return std::thread::sleep(duration);
        };
        let until: *mut AnyObject =
            msg_send![date, dateWithTimeIntervalSinceNow: duration.as_secs_f64()];
        let current: *mut AnyObject = msg_send![run_loop, currentRunLoop];
        let _: () = msg_send![current, runUntilDate: until];
    }
}

fn deliver(title: &str, body: &str, link: Option<(&str, &str)>) -> Result<(), String> {
    // This legacy native API is guarded by class availability. Delivery on supported macOS
    // releases, bundle identity and OS permission still need Phase 7 runtime qualification.
    unsafe {
        let class = AnyClass::get(c"NSUserNotificationCenter")
            .ok_or("macOS notifications are unavailable")?;
        let center: *mut AnyObject = msg_send![class, defaultUserNotificationCenter];
        if center.is_null() {
            return Err("macOS notifications need an installed Moss app bundle".into());
        }
        let notification: *mut AnyObject = msg_send![
            AnyClass::get(c"NSUserNotification").ok_or("macOS notifications are unavailable")?,
            new
        ];
        let _: () = msg_send![notification, setTitle: &*NSString::from_str(title)];
        let _: () = msg_send![notification, setInformativeText: &*NSString::from_str(body)];
        if let Some((server, path)) = link {
            let info: *mut AnyObject = msg_send![
                AnyClass::get(c"NSMutableDictionary")
                    .ok_or("macOS notifications are unavailable")?,
                new
            ];
            for (key, value) in [(SERVER_KEY, server), (PATH_KEY, path)] {
                let _: () = msg_send![info, setObject: &*NSString::from_str(value), forKey: &*NSString::from_str(key)];
            }
            let _: () = msg_send![notification, setUserInfo: info];
            let _: () = msg_send![info, release];
        }
        let _: () = msg_send![center, deliverNotification: notification];
        let _: () = msg_send![notification, release];
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests share the process-wide click folder, so they run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moss click {}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Builds a notification the way `deliver` does, then calls the delegate method the
    /// notification center calls on a click. A real click needs a person at the screen.
    #[test]
    fn click_on_an_alert_asks_the_window_app_for_its_page() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder();
        let _window = crate::link::window_lock(&dir).expect("window lock");
        *CLICK_DATA.lock().unwrap() = Some(dir.clone());
        unsafe {
            let delegate = delegate().expect("delegate class");
            let notification: *mut AnyObject =
                msg_send![AnyClass::get(c"NSUserNotification").unwrap(), new];
            let info: *mut AnyObject =
                msg_send![AnyClass::get(c"NSMutableDictionary").unwrap(), new];
            for (key, value) in [(SERVER_KEY, "s1"), (PATH_KEY, "/tasks")] {
                let _: () = msg_send![info, setObject: &*NSString::from_str(value), forKey: &*NSString::from_str(key)];
            }
            let _: () = msg_send![notification, setUserInfo: info];
            let center: *mut AnyObject = std::ptr::null_mut();
            let _: () = msg_send![delegate, userNotificationCenter: center, didActivateNotification: notification];
            // An alert with no link stores no page, so its click opens nothing.
            let plain: *mut AnyObject =
                msg_send![AnyClass::get(c"NSUserNotification").unwrap(), new];
            let _: () =
                msg_send![delegate, userNotificationCenter: center, didActivateNotification: plain];
        }
        let want = crate::link::Request {
            server: Some("s1".into()),
            path: Some("/tasks".into()),
        };
        assert_eq!(crate::link::take_request(&dir), Some(want));
        assert_eq!(crate::link::take_request(&dir), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A click that starts the notifier arrives in the launch notification. This builds that
    /// notification the way the system does and calls the method the system calls.
    #[test]
    fn click_that_launches_the_notifier_opens_its_page() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder();
        let _window = crate::link::window_lock(&dir).expect("window lock");
        *CLICK_DATA.lock().unwrap() = Some(dir.clone());
        unsafe {
            let delegate = delegate().expect("delegate class");
            let alert: *mut AnyObject =
                msg_send![AnyClass::get(c"NSUserNotification").unwrap(), new];
            let clicked: *mut AnyObject =
                msg_send![AnyClass::get(c"NSMutableDictionary").unwrap(), new];
            for (key, value) in [(SERVER_KEY, "s2"), (PATH_KEY, "/people")] {
                let _: () = msg_send![clicked, setObject: &*NSString::from_str(value), forKey: &*NSString::from_str(key)];
            }
            let _: () = msg_send![alert, setUserInfo: clicked];
            let launch_info: *mut AnyObject =
                msg_send![AnyClass::get(c"NSMutableDictionary").unwrap(), new];
            let _: () = msg_send![launch_info, setObject: alert, forKey: &*NSString::from_str(LAUNCH_ALERT_KEY)];
            let launch: *mut AnyObject = msg_send![AnyClass::get(c"NSNotification").unwrap(),
                notificationWithName: &*NSString::from_str("NSApplicationDidFinishLaunchingNotification"),
                object: std::ptr::null_mut::<AnyObject>(), userInfo: launch_info];
            let _: () = msg_send![delegate, applicationDidFinishLaunching: launch];
            // A plain launch (no clicked alert) opens nothing.
            let plain: *mut AnyObject = msg_send![AnyClass::get(c"NSNotification").unwrap(),
                notificationWithName: &*NSString::from_str("NSApplicationDidFinishLaunchingNotification"),
                object: std::ptr::null_mut::<AnyObject>(), userInfo: std::ptr::null_mut::<AnyObject>()];
            let _: () = msg_send![delegate, applicationDidFinishLaunching: plain];
        }
        let want = crate::link::Request {
            server: Some("s2".into()),
            path: Some("/people".into()),
        };
        assert_eq!(crate::link::take_request(&dir), Some(want));
        assert_eq!(crate::link::take_request(&dir), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    unsafe fn text(value: *mut AnyObject) -> String {
        let bytes: *const std::ffi::c_char = msg_send![value, UTF8String];
        std::ffi::CStr::from_ptr(bytes)
            .to_string_lossy()
            .into_owned()
    }

    /// Reads back every menu as (menu, item, action, key, modifiers), skipping separators.
    unsafe fn read_menus(bar: *mut AnyObject) -> Vec<(String, String, String, String, usize)> {
        let mut out = Vec::new();
        let menus: isize = msg_send![bar, numberOfItems];
        for m in 0..menus {
            let holder: *mut AnyObject = msg_send![bar, itemAtIndex: m];
            let menu: *mut AnyObject = msg_send![holder, submenu];
            let title: *mut AnyObject = msg_send![menu, title];
            let menu_title = text(title);
            let count: isize = msg_send![menu, numberOfItems];
            for i in 0..count {
                let entry: *mut AnyObject = msg_send![menu, itemAtIndex: i];
                let line: bool = msg_send![entry, isSeparatorItem];
                if line {
                    continue;
                }
                let name: *mut AnyObject = msg_send![entry, title];
                let key: *mut AnyObject = msg_send![entry, keyEquivalent];
                let mask: usize = msg_send![entry, keyEquivalentModifierMask];
                let action: Option<Sel> = msg_send![entry, action];
                out.push((
                    menu_title.clone(),
                    text(name),
                    action
                        .map(|a| a.name().to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    text(key),
                    mask,
                ));
            }
        }
        out
    }

    #[test]
    fn menu_bar_has_the_standard_mac_menus_and_shortcuts() {
        let rows = unsafe {
            let (bar, window) = menu_bar().expect("menu bar");
            let title: *mut AnyObject = msg_send![window, title];
            assert_eq!(text(title), "Window");
            let rows = read_menus(bar);
            let _: () = msg_send![bar, release];
            rows
        };
        let want: &[(&str, &str, &str, &str, usize)] = &[
            ("Moss", "About Moss", "orderFrontStandardAboutPanel:", "", 0),
            ("Moss", "Settings\u{2026}", "menuSettings:", ",", COMMAND),
            ("Moss", "Hide Moss", "hide:", "h", COMMAND),
            (
                "Moss",
                "Hide Others",
                "hideOtherApplications:",
                "h",
                COMMAND | OPTION,
            ),
            ("Moss", "Show All", "unhideAllApplications:", "", 0),
            ("Moss", "Quit Moss", "menuQuit:", "q", COMMAND),
            ("Edit", "Undo", "undo:", "z", COMMAND),
            ("Edit", "Redo", "redo:", "z", COMMAND | SHIFT),
            ("Edit", "Cut", "cut:", "x", COMMAND),
            ("Edit", "Copy", "copy:", "c", COMMAND),
            ("Edit", "Paste", "paste:", "v", COMMAND),
            (
                "Edit",
                "Paste and Match Style",
                "pasteAsPlainText:",
                "v",
                COMMAND | OPTION | SHIFT,
            ),
            ("Edit", "Delete", "delete:", "", 0),
            ("Edit", "Select All", "selectAll:", "a", COMMAND),
            (
                "View",
                "Enter Full Screen",
                "toggleFullScreen:",
                "f",
                COMMAND | CONTROL,
            ),
            ("Window", "Minimize", "performMiniaturize:", "m", COMMAND),
            ("Window", "Zoom", "performZoom:", "", 0),
            ("Window", "Close", "performClose:", "w", COMMAND),
            ("Window", "Bring All to Front", "arrangeInFront:", "", 0),
        ];
        let want: Vec<_> = want
            .iter()
            .map(|(m, t, a, k, f)| {
                (
                    m.to_string(),
                    t.to_string(),
                    a.to_string(),
                    k.to_string(),
                    *f,
                )
            })
            .collect();
        assert_eq!(rows, want);
    }

    /// The app's own items reach the app through the menu callback.
    #[test]
    fn quit_and_settings_items_reach_the_app() {
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let record = seen.clone();
        *MENU.lock().unwrap() = Some(Box::new(move |action| record.lock().unwrap().push(action)));
        unsafe {
            let (bar, _) = menu_bar().expect("menu bar");
            let app: *mut AnyObject = msg_send![bar, itemAtIndex: 0isize];
            let app: *mut AnyObject = msg_send![app, submenu];
            for title in ["Settings\u{2026}", "Quit Moss"] {
                let entry: *mut AnyObject =
                    msg_send![app, itemWithTitle: &*NSString::from_str(title)];
                let target: *mut AnyObject = msg_send![entry, target];
                let action: Option<Sel> = msg_send![entry, action];
                let _: *mut AnyObject =
                    msg_send![target, performSelector: action.unwrap(), withObject: entry];
            }
            let _: () = msg_send![bar, release];
        }
        *MENU.lock().unwrap() = None;
        assert_eq!(
            *seen.lock().unwrap(),
            [MenuAction::Settings, MenuAction::Quit]
        );
    }

    #[test]
    fn a_click_without_a_server_or_page_is_ignored() {
        let dir = folder();
        route_click(&dir, None, Some("/tasks".into()));
        route_click(&dir, Some("s1".into()), None);
        assert_eq!(crate::link::take_request(&dir), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

fn login_file(data: &Path) -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("No home folder")?;
    Ok(PathBuf::from(home)
        .join("Library/LaunchAgents")
        .join(format!("app.moss.desktop.{:016x}.plist", install_id(data))))
}
pub fn starts_at_login(data: &Path) -> bool {
    login_file(data).is_ok_and(|p| p.is_file())
}
fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
pub fn set_login(
    data: &Path,
    install: &Path,
    enabled: bool,
    write: impl Fn(&Path, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let path = login_file(data)?;
    if !enabled {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err("Cannot turn off start at login".into()),
        };
    }
    let stable = moss_launcher::launcher(install);
    let versioned = stable.is_file();
    let exe = if versioned {
        stable
    } else {
        std::env::current_exe().map_err(|_| "Cannot find this app")?
    };
    let paths = [&exe, data, install];
    let args = paths
        .iter()
        .map(|p| {
            p.to_str()
                .filter(|s| !s.chars().any(|c| c.is_control()))
                .map(xml)
                .ok_or("The install path is not valid text")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let program = if versioned {
        format!("<string>{}</string><string>moss-app</string><string>--data</string><string>{}</string>", args[0], args[1])
    } else {
        format!("<string>{}</string><string>--data</string><string>{}</string><string>--install</string><string>{}</string>", args[0], args[1], args[2])
    };
    let label = format!("app.moss.desktop.{:016x}", install_id(data));
    let plist = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\"><plist version=\"1.0\"><dict><key>Label</key><string>{label}</string><key>ProgramArguments</key><array>{program}</array><key>RunAtLoad</key><true/><key>LimitLoadToSessionType</key><string>Aqua</string></dict></plist>");
    std::fs::create_dir_all(path.parent().ok_or("No login settings folder")?)
        .map_err(|_| "Cannot create login settings")?;
    write(&path, plist.as_bytes())
}
