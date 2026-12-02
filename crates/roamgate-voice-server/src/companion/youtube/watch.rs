//! The user's YouTube watch position kept in step with what plays under a
//! call, as the YouTube app keeps it: with voice.json's `youtube_account`
//! (the user's own sign-in, as cookies yt-dlp reads), yt-dlp finds the
//! video signed in and hands over its player response (`--dump-pages`),
//! whose `playbackTracking` gives the two report URLs the official player
//! calls. Roamgate calls only those, with the same parameters yt-dlp's
//! `--mark-watched` sends (`ver=2`, `cpn`, `cmt`, `el=detailpage`, and
//! `st`/`et` for a watch-time span): one playback report when the video
//! starts, then a watch-time report every [`WATCHTIME_EVERY_MS`] while it
//! plays and one on each pause, seek, stop and call end. It is not an API
//! YouTube offers: a report that fails is only logged, never the video.

use std::path::Path;
use std::sync::Arc;

use base64::Engine;
use futures_util::future::BoxFuture;
use serde_json::Value;

/// How often a playing video reports its watch time, as the web player.
pub const WATCHTIME_EVERY_MS: f64 = 10_000.0;
/// How long a report may take.
pub const REPORT_TIMEOUT_MS: u64 = 10_000;

/// What a video reports to, signed in as the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchSource {
    /// `playbackTracking.videostatsPlaybackUrl.baseUrl`.
    pub playback: String,
    /// `playbackTracking.videostatsWatchtimeUrl.baseUrl`.
    pub watchtime: String,
    /// The user's youtube.com cookies, as a Cookie header.
    pub cookie: String,
}

/// Sends one report: a GET of `url` with `headers`; its HTTP status.
pub type Report = Arc<
    dyn Fn(String, Vec<(String, String)>) -> BoxFuture<'static, Result<u16, String>> + Send + Sync,
>;

/// Reports over HTTPS.
pub fn http_report() -> Report {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(REPORT_TIMEOUT_MS))
        .build()
        .unwrap_or_default();
    Arc::new(move |url: String, headers: Vec<(String, String)>| {
        let client = client.clone();
        Box::pin(async move {
            let mut request = client.get(&url);
            for (name, value) in headers {
                request = request.header(name, value);
            }
            request
                .send()
                .await
                .map(|response| response.status().as_u16())
                .map_err(|error| error.without_url().to_string())
        })
    })
}

/// The player responses yt-dlp dumped (`--dump-pages`: a "Dumping request
/// to <url>" line, then the page in base64), as JSON.
fn player_responses(stdout: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut lines = stdout.lines();
    while let Some(line) = lines.next() {
        let Some((_, url)) = line.split_once("Dumping request to ") else {
            continue;
        };
        let Some(body) = lines.next() else {
            break;
        };
        if !url.contains("/youtubei/v1/player") {
            continue;
        }
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(body.trim()) else {
            continue;
        };
        if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
            out.push(value);
        }
    }
    out
}

/// The report URLs of the web player's response (`c=WEB`), else of the
/// first response that has them.
pub fn report_urls(stdout: &str) -> Option<(String, String)> {
    let urls: Vec<(String, String)> = player_responses(stdout)
        .iter()
        .filter_map(|response| {
            let tracking = response.get("playbackTracking")?;
            let url = |key: &str| {
                tracking
                    .get(key)?
                    .get("baseUrl")?
                    .as_str()
                    .filter(|url| url.starts_with("https://"))
                    .map(str::to_owned)
            };
            Some((
                url("videostatsPlaybackUrl")?,
                url("videostatsWatchtimeUrl")?,
            ))
        })
        .collect();
    urls.iter()
        .find(|(playback, _)| playback.contains("c=WEB&") || playback.ends_with("c=WEB"))
        .or(urls.first())
        .cloned()
}

/// The Cookie header for `host` from a Netscape cookies file (the one
/// `--cookies` reads and writes): the unexpired cookies of its domain.
pub fn cookie_header(text: &str, host: &str, now_s: i64) -> String {
    let mut pairs = Vec::new();
    for line in text.lines() {
        let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let [domain, _sub, _path, _secure, expires, name, value] = fields.as_slice() else {
            continue;
        };
        let bare = domain.trim_start_matches('.');
        if !(host == bare || host.ends_with(&format!(".{bare}"))) {
            continue;
        }
        let expires: i64 = expires.parse().unwrap_or(0);
        if expires != 0 && expires < now_s {
            continue;
        }
        pairs.push(format!("{name}={value}"));
    }
    pairs.join("; ")
}

/// The Cookie header for the report host from a cookies file.
pub fn cookie_from_file(file: &Path, now_s: i64) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    Some(cookie_header(&text, "s.youtube.com", now_s)).filter(|c| !c.is_empty())
}

/// A client playback nonce, as the player makes one: 16 of its alphabet.
pub fn new_cpn() -> String {
    use rand::Rng;
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";
    let mut rng = rand::rng();
    (0..16)
        .map(|_| ALPHABET[rng.random_range(0..64)] as char)
        .collect()
}

fn seconds(value: f64) -> String {
    format!("{:.3}", value.max(0.0))
}

/// `base` with the report's parameters added (replacing its own).
fn with_params(base: &str, params: &[(&str, String)]) -> String {
    let (path, query) = base.split_once('?').unwrap_or((base, ""));
    let mut kept: Vec<String> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("");
            !params.iter().any(|(name, _)| *name == key)
        })
        .map(str::to_owned)
        .collect();
    for (name, value) in params {
        kept.push(format!("{name}={value}"));
    }
    format!("{path}?{}", kept.join("&"))
}

/// The playback report, `cmt` the position it starts from.
pub fn playback_url(base: &str, cpn: &str, cmt: f64) -> String {
    with_params(
        base,
        &[
            ("ver", "2".into()),
            ("cpn", cpn.into()),
            ("cmt", seconds(cmt)),
            ("el", "detailpage".into()),
        ],
    )
}

/// A watch-time report: the span `st` to `et` played, `cmt` where it is.
pub fn watchtime_url(base: &str, cpn: &str, cmt: f64, st: f64, et: f64) -> String {
    with_params(
        base,
        &[
            ("ver", "2".into()),
            ("cpn", cpn.into()),
            ("cmt", seconds(cmt)),
            ("el", "detailpage".into()),
            ("st", seconds(st)),
            ("et", seconds(et)),
        ],
    )
}

/// One playback's reports: its nonce, and the span not reported yet.
#[derive(Debug, Clone, PartialEq)]
pub struct WatchSync {
    pub source: WatchSource,
    pub headers: Vec<(String, String)>,
    pub cpn: String,
    /// Where the span not reported yet starts.
    pub from: f64,
    /// When the last watch-time report went (monotonic ms).
    pub reported_at: f64,
}

impl WatchSync {
    pub fn new(source: WatchSource, headers: Vec<(String, String)>, at: f64, now: f64) -> Self {
        Self {
            source,
            headers,
            cpn: new_cpn(),
            from: at,
            reported_at: now,
        }
    }

    fn headers(&self) -> Vec<(String, String)> {
        let mut headers = self.headers.clone();
        headers.push(("Cookie".into(), self.source.cookie.clone()));
        headers
    }

    /// The playback report, sent once when it starts.
    pub fn started(&self) -> (String, Vec<(String, String)>) {
        (
            playback_url(&self.source.playback, &self.cpn, self.from),
            self.headers(),
        )
    }

    /// The watch-time report of what played up to `position` (None when
    /// nothing did), the next span starting at `next`.
    pub fn span(
        &mut self,
        position: f64,
        next: f64,
        now: f64,
    ) -> Option<(String, Vec<(String, String)>)> {
        let (st, et) = (self.from, position);
        self.from = next;
        self.reported_at = now;
        (et > st).then(|| {
            (
                watchtime_url(&self.source.watchtime, &self.cpn, et, st, et),
                self.headers(),
            )
        })
    }

    /// Whether a playing video is due its next watch-time report.
    pub fn due(&self, now: f64) -> bool {
        now - self.reported_at >= WATCHTIME_EVERY_MS
    }
}

/// Sends a report; a failure is only logged.
pub fn send(report: &Report, (url, headers): (String, Vec<(String, String)>)) {
    let sending = report(url, headers);
    tokio::spawn(async move {
        let log = crate::server_log::server_log("voice-youtube");
        match sending.await {
            Ok(status) if (200..300).contains(&status) => {}
            Ok(status) => log.warn(
                &format!("youtube watch report answered HTTP {status}"),
                None,
            ),
            Err(error) => log.warn(&format!("youtube watch report failed: {error}"), None),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dump(url: &str, body: &Value) -> String {
        format!(
            "[youtube] Dumping request to {url}\n{}\n",
            base64::engine::general_purpose::STANDARD.encode(body.to_string())
        )
    }

    fn tracking(client: &str) -> Value {
        serde_json::json!({"playbackTracking": {
            "videostatsPlaybackUrl": {"baseUrl": format!("https://s.youtube.com/api/stats/playback?c={client}&docid=x&len=100")},
            "videostatsWatchtimeUrl": {"baseUrl": format!("https://s.youtube.com/api/stats/watchtime?c={client}&docid=x&cmt=1")},
        }})
    }

    #[test]
    fn the_web_players_report_urls_are_taken_from_the_dumped_pages() {
        let stdout = format!(
            "[youtube] Extracting URL\n{}{}{}{{\"title\": \"x\"}}\n",
            dump("https://www.youtube.com/watch?v=x", &serde_json::json!({})),
            dump(
                "https://www.youtube.com/youtubei/v1/player?prettyPrint=false",
                &tracking("ANDROID")
            ),
            dump(
                "https://www.youtube.com/youtubei/v1/player?prettyPrint=false",
                &tracking("WEB")
            ),
        );
        let (playback, watchtime) = report_urls(&stdout).unwrap();
        assert!(playback.contains("c=WEB&"), "{playback}");
        assert!(watchtime.contains("c=WEB&"), "{watchtime}");
        assert_eq!(report_urls("{\"title\": \"x\"}"), None);
    }

    #[test]
    fn the_cookie_header_has_the_domains_unexpired_cookies_http_only_too() {
        let text = "# Netscape HTTP Cookie File\n\
            .youtube.com\tTRUE\t/\tTRUE\t0\tSID\ta\n\
            #HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t2000\tHSID\tb\n\
            .youtube.com\tTRUE\t/\tTRUE\t500\tOLD\tc\n\
            .google.com\tTRUE\t/\tTRUE\t0\tNID\td\n";
        assert_eq!(cookie_header(text, "s.youtube.com", 1000), "SID=a; HSID=b");
    }

    #[test]
    fn reports_carry_the_players_parameters_and_replace_the_bases_own() {
        let base = "https://s.youtube.com/api/stats/watchtime?docid=x&cmt=1&len=100";
        assert_eq!(
            watchtime_url(base, "N", 25.5, 10.0, 25.5),
            "https://s.youtube.com/api/stats/watchtime?docid=x&len=100&ver=2&cpn=N&cmt=25.500&el=detailpage&st=10.000&et=25.500"
        );
        assert_eq!(
            playback_url("https://s.youtube.com/api/stats/playback?docid=x", "N", 0.0),
            "https://s.youtube.com/api/stats/playback?docid=x&ver=2&cpn=N&cmt=0.000&el=detailpage"
        );
        assert_eq!(new_cpn().len(), 16);
    }

    #[test]
    fn a_span_reports_what_played_since_the_last_and_nothing_twice() {
        let source = WatchSource {
            playback: "https://s.youtube.com/p?a=1".into(),
            watchtime: "https://s.youtube.com/w?a=1".into(),
            cookie: "SID=a".into(),
        };
        let mut sync = WatchSync::new(source, vec![("User-Agent".into(), "UA".into())], 30.0, 0.0);
        assert!(!sync.due(9_999.0));
        assert!(sync.due(10_000.0));
        let (url, headers) = sync.span(40.0, 40.0, 10_000.0).unwrap();
        assert!(url.contains("st=30.000&et=40.000"), "{url}");
        assert!(headers.contains(&("Cookie".into(), "SID=a".into())));
        assert!(!sync.due(15_000.0));
        // A seek: what played up to it, the next span from where it went.
        let (url, _) = sync.span(42.0, 120.0, 12_000.0).unwrap();
        assert!(
            url.contains("cmt=42.000&el=detailpage&st=40.000&et=42.000"),
            "{url}"
        );
        assert_eq!(sync.span(120.0, 120.0, 13_000.0), None);
    }
}
