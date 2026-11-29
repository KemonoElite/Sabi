//! Which URLs stay inside Sabi and how outgoing links are cleaned.
//!
//! Port of `ExternalRequestInterceptor.kt` and `fbRedirectSanitizer.kt`.

use url::Url;

/// The address Sabi opens when it isn't started from a link.
pub const HOME_URL: &str = "https://facebook.com/";

/// What to do with a main-frame navigation.
#[derive(Debug, PartialEq, Eq)]
pub enum Navigation {
    /// Load it in the WebView.
    Allow,
    /// Cancel it and hand this (cleaned) URL to another app.
    OpenExternal(String),
    /// Cancel it and do nothing.
    Block,
}

/// Domains whose pages load inside the app.
const INTERNAL_DOMAINS: &[&str] = &["facebook.com", "messenger.com"];

/// Link-shim hosts (`l.facebook.com`, `lm.facebook.com`) that wrap outgoing links.
fn is_link_shim(host: &str) -> bool {
    host.starts_with("l.") || host.starts_with("lm.")
}

/// True for Facebook/Messenger pages that should load in the WebView.
///
/// The Kotlin version used an unanchored regex, so any URL that merely
/// *contained* `facebook.com/` (for example in a query string) was treated as
/// internal. This checks the host instead.
pub fn is_internal(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    let on_domain = INTERNAL_DOMAINS
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")));
    on_domain && !is_link_shim(&host)
}

/// Decides what happens when the page navigates to `url`.
pub fn classify(url: &Url) -> Navigation {
    if is_internal(url) {
        return Navigation::Allow;
    }
    match url.scheme() {
        // Internal WebView pages.
        "about" => Navigation::Allow,
        // Nothing useful to open in another app.
        "blob" | "data" | "javascript" => Navigation::Block,
        _ => Navigation::OpenExternal(sanitize_redirect(url.as_str())),
    }
}

/// Unwraps Facebook's `l.php?u=…` link shim and strips `fbclid` tracking.
/// Returns the input unchanged if it can't be parsed.
pub fn sanitize_redirect(link: &str) -> String {
    let Ok(mut url) = Url::parse(link) else {
        return link.to_owned();
    };

    let is_shim = url.host_str().is_some_and(is_link_shim)
        && url
            .host_str()
            .is_some_and(|h| INTERNAL_DOMAINS.iter().any(|d| h.ends_with(d)))
        && url.path() == "/l.php";
    if is_shim {
        let target = url
            .query_pairs()
            .find(|(k, _)| k == "u")
            .map(|(_, v)| v.into_owned());
        match target.and_then(|t| Url::parse(&t).ok()) {
            Some(t) => url = t,
            None => return link.to_owned(),
        }
    }

    if url.query().is_some() {
        let kept: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(k, _)| k != "fbclid")
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        if kept.is_empty() {
            url.set_query(None);
        } else {
            url.query_pairs_mut().clear().extend_pairs(kept);
        }
    }

    url.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nav(s: &str) -> Navigation {
        classify(&Url::parse(s).unwrap())
    }

    #[test]
    fn facebook_pages_are_internal() {
        for u in [
            "https://facebook.com/",
            "https://m.facebook.com/home.php",
            "https://www.facebook.com/groups/1",
            "https://www.messenger.com/t/1",
        ] {
            assert_eq!(nav(u), Navigation::Allow, "{u}");
        }
    }

    #[test]
    fn lookalike_and_shim_hosts_are_external() {
        assert!(!is_internal(&Url::parse("https://evilfacebook.com/").unwrap()));
        assert!(!is_internal(&Url::parse("https://example.com/?r=https://facebook.com/").unwrap()));
        assert!(!is_internal(&Url::parse("https://l.facebook.com/l.php?u=x").unwrap()));
        assert!(!is_internal(&Url::parse("https://lm.facebook.com/l.php?u=x").unwrap()));
    }

    #[test]
    fn unwraps_link_shim_and_strips_fbclid() {
        let link = "https://l.facebook.com/l.php?u=https%3A%2F%2Fexample.com%2Fa%3Fx%3D1%26fbclid%3Dabc&h=AT0";
        assert_eq!(nav(link), Navigation::OpenExternal("https://example.com/a?x=1".into()));
    }

    #[test]
    fn strips_only_fbclid() {
        assert_eq!(
            sanitize_redirect("https://example.com/p?fbclid=1"),
            "https://example.com/p"
        );
        assert_eq!(
            sanitize_redirect("https://example.com/p?a=b%20c&fbclid=1#top"),
            "https://example.com/p?a=b+c#top"
        );
    }

    #[test]
    fn non_web_schemes() {
        assert_eq!(nav("about:blank"), Navigation::Allow);
        assert_eq!(nav("blob:https://m.facebook.com/123"), Navigation::Block);
        assert_eq!(nav("mailto:a@b.c"), Navigation::OpenExternal("mailto:a@b.c".into()));
    }

    #[test]
    fn bad_input_is_returned_unchanged() {
        assert_eq!(sanitize_redirect("not a url"), "not a url");
        assert_eq!(
            sanitize_redirect("https://l.facebook.com/l.php?h=1"),
            "https://l.facebook.com/l.php?h=1"
        );
    }
}
