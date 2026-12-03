//! Which gh credentials a call may see (workspace/github-auth.ts): a
//! token in the environment is for gh's configured host (`GH_HOST`, else
//! github.com), never for a host a chat link or a remote named.

use roamgate_exec::quote::shell_quote;

/// The variables gh reads a token from.
pub const GITHUB_TOKENS: [&str; 4] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
];

/// The variables glab reads a token from.
pub const GITLAB_TOKENS: [&str; 3] = ["GITLAB_TOKEN", "GITLAB_ACCESS_TOKEN", "OAUTH_TOKEN"];

/// The variables of `vars` a gh call for `host` must not see: every token
/// unless `host` is gh's configured one (`githubCliEnvironment`). No host:
/// a call that names none gets no token.
pub fn github_cli_unset_in(
    host: Option<&str>,
    vars: impl IntoIterator<Item = (String, String)>,
) -> Vec<String> {
    let vars: Vec<(String, String)> = vars.into_iter().collect();
    let configured = vars
        .iter()
        .find(|(key, _)| key == "GH_HOST")
        .map(|(_, value)| value.to_lowercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "github.com".to_owned());
    if host.is_some_and(|host| host == configured) {
        return Vec::new();
    }
    vars.into_iter()
        .map(|(key, _)| key)
        .filter(|key| GITHUB_TOKENS.contains(&key.to_uppercase().as_str()))
        .collect()
}

/// [`github_cli_unset_in`] of this process's environment.
pub fn github_cli_unset(host: Option<&str>) -> Vec<String> {
    github_cli_unset_in(
        host,
        std::env::vars_os().filter_map(|(key, value)| {
            Some((
                key.into_string().ok()?,
                value.into_string().unwrap_or_default(),
            ))
        }),
    )
}

/// The same for a shell line on the checkout's host, whose environment
/// is its own (`githubCliTokenGuard`): it ends with `;`, to put before the
/// command.
pub fn github_cli_token_guard(host: Option<&str>) -> String {
    let unset = format!("unset {};", GITHUB_TOKENS.join(" "));
    // A host from a chat link must not inherit credentials for another host.
    match host {
        Some(host) => format!(
            "if [ \"${{GH_HOST:-github.com}}\" != {} ]; then {unset} fi;",
            shell_quote(host)
        ),
        None => unset,
    }
}

/// glab's token variables removed, on a shell line (`unset ...;`).
pub fn gitlab_cli_token_guard() -> String {
    format!("unset {};", GITLAB_TOKENS.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn an_environment_token_goes_only_to_its_configured_github_host() {
        let env = vars(&[
            ("GH_HOST", "Primary.example"),
            ("GH_ENTERPRISE_TOKEN", "test-placeholder"),
            ("github_token", "test-placeholder"),
            ("PATH", "/bin"),
        ]);
        assert_eq!(
            github_cli_unset_in(Some("other.example"), env.clone()),
            ["GH_ENTERPRISE_TOKEN", "github_token"]
        );
        assert!(github_cli_unset_in(Some("primary.example"), env.clone()).is_empty());
        // A call naming no host gets none.
        assert_eq!(github_cli_unset_in(None, env).len(), 2);
        // Without GH_HOST, the configured host is github.com.
        let plain = vars(&[("GH_TOKEN", "test-placeholder")]);
        assert!(github_cli_unset_in(Some("github.com"), plain.clone()).is_empty());
        assert_eq!(
            github_cli_unset_in(Some("ghe.example"), plain),
            ["GH_TOKEN"]
        );
    }

    #[test]
    fn the_shell_guard_checks_the_remote_hosts_gh_host() {
        assert_eq!(
            github_cli_token_guard(Some("ghe.example")),
            "if [ \"${GH_HOST:-github.com}\" != 'ghe.example' ]; then unset GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GITHUB_ENTERPRISE_TOKEN; fi;"
        );
        assert_eq!(
            github_cli_token_guard(None),
            "unset GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GITHUB_ENTERPRISE_TOKEN;"
        );
        assert_eq!(
            gitlab_cli_token_guard(),
            "unset GITLAB_TOKEN GITLAB_ACCESS_TOKEN OAUTH_TOKEN;"
        );
    }
}
