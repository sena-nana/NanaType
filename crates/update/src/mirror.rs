pub use nanatype_net::mirror::BUILTIN_PROXIES as BUILTIN;

/// Where release files are fetched from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    /// github.com itself.
    Direct,
    /// A proxy taking the original URL after this prefix.
    Prefix(String),
}

impl Source {
    /// A user-supplied proxy prefix: an `https://` address, or `http://` on
    /// this machine. A missing trailing slash is added.
    pub fn prefix(text: &str) -> Option<Self> {
        nanatype_net::mirror::normalize_mirror_prefix(text).map(Self::Prefix)
    }

    /// The built-in proxies, in fallback order.
    pub fn builtin() -> impl Iterator<Item = Self> {
        BUILTIN.iter().map(|p| Self::Prefix((*p).into()))
    }

    /// `url` as fetched through this source.
    pub fn url(&self, url: &str) -> String {
        match self {
            Self::Direct => url.into(),
            Self::Prefix(prefix) => format!("{prefix}{url}"),
        }
    }

    /// A short name for progress text: `GitHub` or the proxy's host.
    pub fn label(&self) -> String {
        match self {
            Self::Direct => "GitHub".into(),
            Self::Prefix(prefix) => prefix
                .split("://")
                .nth(1)
                .and_then(|r| r.split('/').next())
                .unwrap_or(prefix)
                .into(),
        }
    }
}
