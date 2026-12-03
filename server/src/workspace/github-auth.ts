const TOKENS = [
  "GH_TOKEN",
  "GITHUB_TOKEN",
  "GH_ENTERPRISE_TOKEN",
  "GITHUB_ENTERPRISE_TOKEN",
];

export function githubCliEnvironment(host: string | undefined) {
  const env = { ...process.env };
  if (!host || host !== (process.env.GH_HOST?.toLowerCase() || "github.com")) {
    for (const key of Object.keys(env))
      if (TOKENS.includes(key.toUpperCase())) delete env[key];
  }
  return env;
}

export function githubCliTokenGuard(
  host: string | undefined,
  shQuote: (value: string) => string,
): string {
  const unset = "unset " + TOKENS.join(" ") + ";";
  // A host from a chat link must not inherit credentials for another host.
  return host
    ? 'if [ "${GH_HOST:-github.com}" != ' +
        shQuote(host) +
        " ]; then " +
        unset +
        " fi;"
    : unset;
}
