use url::Url;

pub const DEFAULT_NOTION_URL: &str = "https://www.notion.so/login";
const NOTION_BASE_URL: &str = "https://www.notion.so";

const NOTION_DOMAINS: &[&str] = &["notion.so", "notion.site", "notion.com"];

const IN_APP_SUPPORT_DOMAINS: &[&str] = &[
    "notionusercontent.com",
    "accounts.google.com",
    "appleid.apple.com",
    "login.microsoftonline.com",
    "login.live.com",
    "okta.com",
    "auth0.com",
    "challenges.cloudflare.com",
    "hcaptcha.com",
    "recaptcha.net",
    "gstatic.com",
    "googleapis.com",
];

fn host_matches(host: &str, domains: &[&str]) -> bool {
    let host_lower = host.to_ascii_lowercase();
    domains
        .iter()
        .any(|d| host_lower == *d || host_lower.ends_with(&format!(".{d}")))
}

pub fn is_notion_host(host: &str) -> bool {
    host_matches(host, NOTION_DOMAINS)
}

pub fn is_web_navigation_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https" | "about" | "blob" | "data")
}

pub fn is_in_app_url(url: &Url) -> bool {
    match url.scheme() {
        "about" | "blob" | "data" => true,
        "http" | "https" => url
            .host_str()
            .is_some_and(|h| is_notion_host(h) || host_matches(h, IN_APP_SUPPORT_DOMAINS)),
        _ => false,
    }
}

pub fn is_popup_in_app(url: &Url) -> bool {
    match url.scheme() {
        "about" => true,
        "https" => url
            .host_str()
            .is_some_and(|h| is_notion_host(h) || host_matches(h, IN_APP_SUPPORT_DOMAINS)),
        _ => false,
    }
}

pub fn notion_deep_link_to_https(raw: &str) -> Option<Url> {
    let parsed = Url::parse(raw.trim()).ok()?;
    if parsed.scheme() != "notion" {
        return None;
    }

    let host = parsed.host_str().unwrap_or("");
    let mut target = if is_notion_host(host) {
        let mut u = Url::parse(&format!("https://{host}")).ok()?;
        u.set_path(parsed.path());
        u.set_query(parsed.query());
        u.set_fragment(parsed.fragment());
        u
    } else if host.is_empty() {
        let mut u = Url::parse(NOTION_BASE_URL).ok()?;
        u.set_path(parsed.path());
        u.set_query(parsed.query());
        u.set_fragment(parsed.fragment());
        u
    } else {
        // Links like notion://Page-Title-1234567890abcdef treat the first segment as host.
        let path_suffix = parsed.path().trim_start_matches('/');
        let combined_path = if path_suffix.is_empty() {
            format!("/{host}")
        } else {
            format!("/{host}/{path_suffix}")
        };
        let mut u = Url::parse(NOTION_BASE_URL).ok()?;
        u.set_path(&combined_path);
        u.set_query(parsed.query());
        u.set_fragment(parsed.fragment());
        u
    };

    if target.scheme() != "https" || !target.host_str().is_some_and(is_notion_host) {
        return None;
    }
    if target.path().is_empty() {
        target.set_path("/");
    }
    Some(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_notion_and_oauth_urls_in_app() {
        let allowed = [
            "https://www.notion.so/login",
            "https://app.notion.com/workspace",
            "https://myteam.notion.site/Public-Page",
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://appleid.apple.com/auth/authorize",
            "https://login.microsoftonline.com/common/oauth2",
            "about:blank",
        ];
        for raw in allowed {
            let url = Url::parse(raw).unwrap();
            assert!(is_in_app_url(&url), "expected in-app: {raw}");
        }
    }

    #[test]
    fn routes_external_urls_out_of_app() {
        let external = [
            "https://github.com/thaus03/notion-linux",
            "https://example.com/docs",
            "https://not-notion.so.evil.com/phish",
            "mailto:user@example.com",
        ];
        for raw in external {
            let url = Url::parse(raw).unwrap();
            assert!(!is_in_app_url(&url), "expected external: {raw}");
            assert!(!is_popup_in_app(&url), "expected external popup: {raw}");
        }
    }

    #[test]
    fn converts_notion_deep_links_with_host() {
        let converted =
            notion_deep_link_to_https("notion://www.notion.so/workspace/Page-123?pvs=4#block")
                .unwrap();
        assert_eq!(
            converted.as_str(),
            "https://www.notion.so/workspace/Page-123?pvs=4#block"
        );
    }

    #[test]
    fn converts_notion_deep_links_with_page_slug_as_host() {
        let converted = notion_deep_link_to_https("notion://My-Page-abcdef123456").unwrap();
        assert_eq!(
            converted.as_str(),
            "https://www.notion.so/My-Page-abcdef123456"
        );
    }

    #[test]
    fn rejects_non_notion_schemes() {
        assert!(notion_deep_link_to_https("https://www.notion.so").is_none());
        assert!(notion_deep_link_to_https("javascript:alert(1)").is_none());
    }
}
