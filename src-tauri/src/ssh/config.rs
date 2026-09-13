//! Resolve a host alias against `~/.ssh/config`.
//!
//! mdview reuses the user's existing SSH setup. Given an alias like `myhost`,
//! we look up its HostName, User, Port, IdentityFile(s), and ProxyJump so
//! connecting feels exactly like `ssh myhost`. Missing entries fall back to
//! sensible defaults (hostname = the alias itself, port 22, the current local
//! username).

use std::io::BufReader;
use std::path::PathBuf;

use ssh2_config::{ParseRule, SshConfig};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedHost {
    pub alias: String,
    pub hostname: String,
    pub port: u16,
    pub user: String,
    pub identity_files: Vec<PathBuf>,
    /// `ProxyJump` hops, outermost first. Each is a `[user@]host[:port]` spec
    /// where `host` may itself be an alias in the config.
    pub proxy_jump: Vec<String>,
}

/// Resolve against the user's default `~/.ssh/config` (best-effort).
pub fn resolve(alias: &str) -> ResolvedHost {
    let default_user = current_username();
    match load_default_config() {
        Some(config) => resolve_from(&config, alias, &default_user),
        None => ResolvedHost {
            alias: alias.to_string(),
            hostname: alias.to_string(),
            port: 22,
            user: default_user,
            identity_files: Vec::new(),
            proxy_jump: Vec::new(),
        },
    }
}

/// Resolve against an already-parsed config. Pure and unit-testable.
pub fn resolve_from(config: &SshConfig, alias: &str, default_user: &str) -> ResolvedHost {
    let params = config.query(alias);
    ResolvedHost {
        alias: alias.to_string(),
        hostname: params
            .host_name
            .as_deref()
            .map(|pattern| expand_tokens(pattern, alias))
            .unwrap_or_else(|| alias.to_string()),
        port: params.port.unwrap_or(22),
        user: params.user.clone().unwrap_or_else(|| default_user.to_string()),
        identity_files: params.identity_file.clone().unwrap_or_default(),
        proxy_jump: params.proxy_jump.clone().unwrap_or_default(),
    }
}

/// Expand the tokens ssh allows in `HostName`. `%h` is the name as given —
/// `HostName %h` in a wildcard block is a common way to say "use it verbatim" —
/// and `%%` is a literal `%`. Anything else is left alone.
fn expand_tokens(pattern: &str, alias: &str) -> String {
    if !pattern.contains('%') {
        return pattern.to_string();
    }
    let mut out = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('h') => out.push_str(alias),
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

fn load_default_config() -> Option<SshConfig> {
    let path = dirs::home_dir()?.join(".ssh").join("config");
    let file = std::fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    SshConfig::default()
        .parse(&mut reader, ParseRule::ALLOW_UNKNOWN_FIELDS)
        .ok()
}

fn current_username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| "root".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    fn parse(text: &str) -> SshConfig {
        let mut reader = BufReader::new(text.as_bytes());
        SshConfig::default()
            .parse(&mut reader, ParseRule::ALLOW_UNKNOWN_FIELDS)
            .expect("parse config")
    }

    #[test]
    fn resolves_explicit_host_entry() {
        let cfg = parse(
            "Host myhost\n    HostName example.com\n    User alice\n    Port 2222\n",
        );
        let r = resolve_from(&cfg, "myhost", "fallback");
        assert_eq!(r.hostname, "example.com");
        assert_eq!(r.user, "alice");
        assert_eq!(r.port, 2222);
    }

    #[test]
    fn falls_back_to_alias_and_defaults_when_absent() {
        let cfg = parse("Host other\n    HostName other.example\n");
        let r = resolve_from(&cfg, "unlisted", "defaultuser");
        assert_eq!(r.hostname, "unlisted"); // alias used as hostname
        assert_eq!(r.port, 22);
        assert_eq!(r.user, "defaultuser");
    }

    #[test]
    fn hostname_percent_h_expands_to_the_alias() {
        let cfg = parse("Host *.example.com\n    HostName %h\n    User alice\n");
        let r = resolve_from(&cfg, "box.example.com", "fallback");
        assert_eq!(r.hostname, "box.example.com");
        assert_eq!(r.user, "alice");
    }

    #[test]
    fn hostname_double_percent_is_a_literal_percent() {
        let cfg = parse("Host h\n    HostName a%%b\n");
        assert_eq!(resolve_from(&cfg, "h", "u").hostname, "a%b");
    }

    #[test]
    fn hostname_without_tokens_is_untouched() {
        let cfg = parse("Host h\n    HostName plain.example\n");
        assert_eq!(resolve_from(&cfg, "h", "u").hostname, "plain.example");
    }

    #[test]
    fn proxy_jump_is_resolved() {
        let cfg = parse("Host target\n    HostName t.example\n    ProxyJump gateway\n");
        assert_eq!(resolve_from(&cfg, "target", "u").proxy_jump, ["gateway"]);
    }

    #[test]
    fn default_port_when_unspecified() {
        let cfg = parse("Host h\n    HostName h.example\n    User bob\n");
        let r = resolve_from(&cfg, "h", "fallback");
        assert_eq!(r.port, 22);
        assert_eq!(r.user, "bob");
    }
}
