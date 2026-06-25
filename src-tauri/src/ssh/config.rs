//! Resolve a host alias against `~/.ssh/config`.
//!
//! mdview reuses the user's existing SSH setup. Given an alias like `myhost`,
//! we look up its HostName, User, Port, and IdentityFile(s) so connecting feels
//! exactly like `ssh myhost`. Missing entries fall back to sensible defaults
//! (hostname = the alias itself, port 22, the current local username).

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
        },
    }
}

/// Resolve against an already-parsed config. Pure and unit-testable.
pub fn resolve_from(config: &SshConfig, alias: &str, default_user: &str) -> ResolvedHost {
    let params = config.query(alias);
    ResolvedHost {
        alias: alias.to_string(),
        hostname: params.host_name.clone().unwrap_or_else(|| alias.to_string()),
        port: params.port.unwrap_or(22),
        user: params.user.clone().unwrap_or_else(|| default_user.to_string()),
        identity_files: params.identity_file.clone().unwrap_or_default(),
    }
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
    fn default_port_when_unspecified() {
        let cfg = parse("Host h\n    HostName h.example\n    User bob\n");
        let r = resolve_from(&cfg, "h", "fallback");
        assert_eq!(r.port, 22);
        assert_eq!(r.user, "bob");
    }
}
