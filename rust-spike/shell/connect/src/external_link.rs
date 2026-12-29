//! Decides what to do with a link the page tries to follow, and opens outside links in the
//! user's normal browser.

/// What the window does with an address the page wants to load.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// Load it in the window.
    Stay,
    /// Hand it to the user's default browser.
    OpenExternally,
    /// Do nothing (file:, javascript:, custom schemes, junk).
    Refuse,
}

/// `inside` says whether the address belongs to Moss (an app page or the connected server).
pub fn decide(url: &str, inside: bool) -> Decision {
    if inside {
        return Decision::Stay;
    }
    match url::Url::parse(url) {
        Ok(parsed) if matches!(parsed.scheme(), "http" | "https") && parsed.host().is_some() => {
            Decision::OpenExternally
        }
        _ => Decision::Refuse,
    }
}

/// The parsed, normalized form of an address that may open outside, or `None`.
fn normalized(url: &str) -> Option<url::Url> {
    if decide(url, false) != Decision::OpenExternally {
        return None;
    }
    url::Url::parse(url).ok()
}

/// Opens an http(s) address in the default browser. Anything else is ignored.
pub fn open(url: &str) {
    let Some(url) = normalized(url) else { return };
    let url = url.as_str();
    // The address is passed as one argument, never through a shell.
    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open").arg(url).spawn();
    #[cfg(windows)]
    let spawned = std::process::Command::new("rundll32")
        .arg("url.dll,FileProtocolHandler")
        .arg(url)
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let spawned = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Ok(mut child) = spawned {
        // Reap the helper so it does not linger as a zombie.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moss_pages_stay_inside() {
        assert_eq!(decide("https://moss.example/app", true), Decision::Stay);
    }

    #[test]
    fn outside_web_links_open_in_the_browser() {
        assert_eq!(
            decide("https://claude.ai/login?x=1", false),
            Decision::OpenExternally
        );
        assert_eq!(
            decide("HTTP://example.com/", false),
            Decision::OpenExternally
        );
    }

    #[test]
    fn other_schemes_are_refused() {
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,hi",
            "ms-settings:network",
            "about:blank",
            "not a url",
            "",
        ] {
            assert_eq!(decide(url, false), Decision::Refuse, "{url}");
        }
    }

    #[test]
    fn launched_address_is_the_normalized_one() {
        let parsed = normalized(" https://a.example/\n-x").expect("opens");
        assert_eq!(parsed.as_str(), "https://a.example/-x");
        assert!(normalized("file:///etc/passwd").is_none());
    }

    #[test]
    fn app_scheme_pages_stay_inside() {
        assert_eq!(decide("moss-app://localhost/", true), Decision::Stay);
    }
}
