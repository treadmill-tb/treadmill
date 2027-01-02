use anyhow::Context;
use serde::Deserialize;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;
use treadmill_rs::util::Secret;
use treadmill_rs::util::chrono::duration as human_duration;

#[derive(Debug, Clone, Deserialize)]
pub struct SwitchboardConfig {
    /// Configuration for connecting to PostgreSQL server.
    pub database: DatabaseConfig,
    /// Configuration of the HTTP server.
    pub server: ServerConfig,
    /// Configuration of the Switchboard service.
    pub service: ServiceConfig,
    /// OAuth login providers. Optional: a deployment without any provider
    /// configured simply cannot issue interactive logins.
    #[serde(default)]
    pub oauth: OAuthConfig,
    /// Log streaming via NATS/JetStream. Absent (the default) disables the
    /// feature: jobs dispatch without a log-streaming destination and the
    /// read-token API is unavailable.
    #[serde(default)]
    pub log_streaming: Option<LogStreamingConfig>,
    /// Gateway access to the services a job announces. Absent (the default)
    /// disables the feature: jobs get no gateway in their environment and the
    /// service-token API is unavailable.
    #[serde(default)]
    pub job_gateway: Option<JobGatewayConfig>,
    /// Sentry error reporting. Default: disabled.
    #[serde(default)]
    pub sentry: Option<SentryConfig>,
}

/// Sentry error reporting. See [`crate::observability`].
#[derive(Debug, Clone, Deserialize)]
pub struct SentryConfig {
    /// Ingest DSN.
    pub dsn: String,
    /// Sentry environment, e.g. `production`.
    #[serde(default)]
    pub environment: Option<String>,
    /// Release identifier.
    #[serde(default)]
    pub release: Option<String>,
    /// Lowest level reported as a Sentry issue. `warn` (the default) or
    /// `error`; anything below stays a breadcrumb or is not reported at all.
    #[serde(default = "default_sentry_event_level")]
    pub event_level: SentryEventLevel,
    /// Fraction of events actually sent, 0.0..=1.0.
    #[serde(default = "default_sentry_sample_rate")]
    pub sample_rate: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SentryEventLevel {
    Warn,
    Error,
}

fn default_sentry_event_level() -> SentryEventLevel {
    SentryEventLevel::Warn
}

fn default_sentry_sample_rate() -> f32 {
    1.0
}

impl SwitchboardConfig {
    /// Whether `url` is an allowed interactive-login `return_to` target: an
    /// exact match against [`OAuthConfig::return_to_allowlist`].
    ///
    /// The login code the callback appends to `return_to` is a token-minting
    /// capability; every `return_to` MUST pass this check, both when a flow is
    /// initiated and again at the callback (the config may change mid-flow).
    pub fn return_to_allowed(&self, url: &str) -> bool {
        self.oauth.return_to_allowlist.iter().any(|a| a == url)
    }
}

/// Configuration for host/supervisor log streaming over NATS + JetStream.
///
/// Supervisor console output is published to a per-job JetStream stream; the
/// switchboard mints short-lived, per-job **bearer** user JWTs that the NATS
/// server validates against the scope it grants.
#[derive(Debug, Clone, Deserialize)]
pub struct LogStreamingConfig {
    /// NATS client URL the supervisors and read clients connect to (e.g.
    /// `nats://nats.example:4222`). Handed to supervisors in `StartJobMessage`
    /// and returned to read clients alongside their token. Non-secret.
    pub nats_url: String,
    /// NATS **WebSocket** URL (e.g. `wss://nats.example:443`), returned to
    /// read clients instead of `nats_url` when set. Browsers cannot speak the
    /// plain TCP client protocol, so any deployment serving the web console
    /// must point this at the server's `websocket` listener. Non-secret.
    #[serde(default)]
    pub websocket_url: Option<String>,
    /// JetStream domain, if the server is configured with one. Usually unset.
    #[serde(default)]
    pub jetstream_domain: Option<String>,
    /// NATS account **signing seed** (an nkey account seed, `SA…`) used to sign
    /// the per-job user JWTs. The matching account public key is derived from
    /// this seed, so it doubles as the JWT issuer.
    ///
    /// SECRET — supply via `TML_LOG_STREAMING__ACCOUNT_SEED`, never on-disk
    /// config (project convention). Unrelated to the opaque API token in
    /// `auth/token.rs`.
    pub account_seed: String,
}

fn default_job_gateway_endpoint_port() -> u16 {
    443
}

/// Configuration of a single job service gateway.
///
/// Services are published as `<service>-<job-id>.<domain>:<port>`, with
/// `<domain>` and `<port>` determined by this configuration entry.
#[derive(Debug, Clone, Deserialize)]
pub struct JobGatewayEndpoint {
    /// Base domain of the job service gateway, individual services are assumed
    /// to be reachable as a subdomain of this domain (as documented on this
    /// type).
    pub base_domain: String,
    /// Port of the job service gateway (defaults to :443).
    #[serde(default = "default_job_gateway_endpoint_port")]
    pub port: u16,
}

/// Configuration for reaching a job's announced services through a gateway.
///
/// Services are published as `<service>-<job-id>.<domain>` at stateless
/// gateways that admit a request only against a switchboard-minted token. See
/// [`crate::job_gateway`].
#[derive(Debug, Clone, Deserialize)]
pub struct JobGatewayConfig {
    /// The `iss` of every minted service token, e.g.
    /// `https://switchboard.example`. Non-secret.
    pub issuer: String,
    /// The gateway endpoints a job's services are reachable under. First is
    /// used as primary gateway.
    pub endpoints: Vec<JobGatewayEndpoint>,
    /// Lifetime of a minted service token.
    #[serde(
        with = "treadmill_rs::util::human_duration",
        default = "default_token_ttl"
    )]
    pub token_ttl: Duration,
    /// Ed25519 private key **seed**, hex-encoded; whose public key and `kid`
    /// are derived at startup.
    ///
    /// SECRET, supply via `TML_JOB_GATEWAY__SIGNING_KEY`.
    pub signing_key: String,
}

fn default_token_ttl() -> Duration {
    Duration::from_secs(7 * 24 * 60 * 60)
}

/// OAuth login provider configuration. Each provider is independently optional.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct OAuthConfig {
    /// GitHub login, if configured.
    pub github: Option<GitHubOAuthConfig>,
    /// Development-only mock login, if configured. See [`MockOAuthConfig`].
    pub mock: Option<MockOAuthConfig>,
    /// The exact URLs a browser frontend may declare as its `return_to` when
    /// initiating a login (`GET /auth/{provider}/login?return_to=…`), e.g.
    /// `https://console.example/auth/landing`. One entry per frontend; matched
    /// by exact string comparison (no prefix or origin matching), so this list
    /// carries no open-redirect surface.
    ///
    /// The callback `302`-redirects a flow with a `return_to` there, carrying
    /// the single-use `?login_code=…`, which the frontend
    /// exchanges server-to-server at `POST /auth/login/complete` for the
    /// session token. The code is a token-minting capability, so an
    /// unvalidated `return_to` would hand account takeover to an
    /// attacker-chosen URL — never bypass this list. Flows that declare no
    /// `return_to` (programmatic clients) receive JSON instead; the two styles
    /// coexist per-request on one deployment.
    #[serde(default)]
    pub return_to_allowlist: Vec<String>,
}

/// Configuration for GitHub OAuth login.
///
/// The endpoint URLs default to GitHub's production endpoints but are
/// overridable so tests can point the flow at a local mock server, exercising
/// the full authorization-code exchange without a third-party dependency.
#[derive(Debug, Clone, Deserialize)]
pub struct GitHubOAuthConfig {
    /// OAuth app client id.
    pub client_id: String,
    /// OAuth app client secret.
    pub client_secret: Secret<String>,
    /// Absolute URL the provider redirects back to (must match the OAuth app's
    /// configured callback), e.g. `https://switchboard.example/api/v1/auth/github/callback`.
    pub redirect_url: String,
    /// Authorization endpoint (where the user is sent to approve access).
    #[serde(default = "default_github_auth_url")]
    pub auth_url: String,
    /// Token endpoint (where the authorization code is exchanged for a token).
    #[serde(default = "default_github_token_url")]
    pub token_url: String,
    /// Base URL of the provider's REST API (used to fetch the user profile and
    /// verified emails). A trailing slash, if present, is ignored.
    #[serde(default = "default_github_api_base_url")]
    pub api_base_url: String,
}

/// Configuration for the **development-only** mock OAuth provider.
///
/// The mock provider mints a valid session token for one of a small set of
/// built-in, pre-defined identities with **no authentication whatsoever** — it
/// is a deliberate auth bypass for local development and testing, and relies on
/// no external web service. It is OFF unless `enabled = true`.
///
/// DANGER: enabling this on a reachable deployment turns it into an open door.
/// There is no compile-time guard; the only protection is this flag, a loud
/// warning at startup, and a warning on every mock login. Never enable it in
/// production.
#[derive(Debug, Clone, Deserialize)]
pub struct MockOAuthConfig {
    /// Whether the mock provider is active. Defaults to false so merely having
    /// the section present (e.g. via a stray env var) is not sufficient.
    #[serde(default)]
    pub enabled: bool,
}

fn default_current_tos_version() -> i32 {
    1
}
fn default_github_auth_url() -> String {
    "https://github.com/login/oauth/authorize".to_string()
}
fn default_github_token_url() -> String {
    "https://github.com/login/oauth/access_token".to_string()
}
pub(crate) fn default_github_api_base_url() -> String {
    "https://api.github.com".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct DatabaseConfig {
    /// IP address of database server, OR path to Unix socket.
    ///
    /// **NOTE**: if this is a path to a unix socket, `port` MUST be set to `None`.
    pub host: String,
    /// Port of the database server, or `None` if using a Unix socket.
    pub port: Option<u16>,
    /// Name of the database to connect to.
    pub database: String,
    /// Name of the user to connect with.
    pub user: String,
    /// Authentication credentials, if necessary.
    pub auth: Option<DatabaseCredentials>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseCredentials {
    /// Use a password to connect to the database.
    Password(String),
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    /// Socket address to bind to.
    pub bind_address: SocketAddr,
    /// Header names, in priority order, to trust for the real client address
    /// when the switchboard runs behind a reverse proxy (e.g.
    /// `["X-Forwarded-For"]`). Empty (the default) means trust ONLY the raw
    /// socket peer address: never read these headers unless a trusted proxy is
    /// known to set them, or a client could spoof its recorded address.
    #[serde(default)]
    pub trusted_proxy_headers: Vec<String>,
    /// Origins allowed to call the API cross-origin from a browser (e.g. a
    /// separately-hosted web console): exact `scheme://host[:port]` matches,
    /// or the single entry `"*"` to allow any origin. Empty (the default)
    /// emits no CORS headers at all, so browsers only permit same-origin use.
    ///
    /// The API is pure bearer-token (no cookies), so a wide-open `"*"` leaks
    /// no ambient credentials today; the allowlist exists as posture against
    /// anything cookie- or session-shaped appearing later. An origin listed
    /// here is NOT thereby a valid login `return_to` target — that is
    /// [`OAuthConfig::return_to_allowlist`], which matches full URLs.
    #[serde(default)]
    pub cors_allowed_origins: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServiceConfig {
    /// The Terms of Service version currently in force. A user whose
    /// `users.tos_accepted_version` is below this (or NULL) must (re-)accept the
    /// ToS before a token is issued; a newly-registering user accepts at this
    /// version. Bump it to force everyone through the interstitial again. The
    /// served ToS text is [`crate::routes::auth::TOS_TEXT`].
    #[serde(default = "default_current_tos_version")]
    pub current_tos_version: i32,
    /// Default lifetime of a user session token.
    #[serde(with = "human_duration")]
    pub default_token_timeout: chrono::TimeDelta,
    /// Default lease duration for a new job -- how long it is guaranteed to run
    /// before `lease_expiry_action` applies.
    #[serde(with = "human_duration")]
    pub default_job_lease: chrono::TimeDelta,
    /// Default time a job can be queued before it may be culled.
    #[serde(with = "human_duration")]
    pub default_queue_timeout: chrono::TimeDelta,
    /// Default interval between job-supervisor matching passes
    #[serde(with = "human_duration")]
    pub match_interval: chrono::TimeDelta,
    /// How recently a host's worker must have heartbeat (`hosts.last_seen_at`)
    /// for the scheduler to consider the host live and dispatch onto it. Should
    /// be a small multiple of `supervisor_ping_interval` so a single missed tick
    /// doesn't take a host out of rotation.
    #[serde(with = "human_duration")]
    pub host_liveness_timeout: chrono::TimeDelta,
    /// How often the switchboard should send PING messages to supervisor.
    #[serde(with = "treadmill_rs::util::human_duration")]
    pub supervisor_ping_interval: Duration,
    /// Time without a PONG response from a supervisor before the switchboard
    /// closes the connection.
    #[serde(with = "treadmill_rs::util::human_duration")]
    pub supervisor_pong_dead: Duration,
    /// How often the per-host worker runs a reconcile pass, converging the DB's
    /// desired state against the supervisor's reported state (and dispatching
    /// newly-scheduled jobs). Kept separate from `supervisor_ping_interval`: it
    /// sets scheduling latency, not liveness-detection cadence.
    #[serde(with = "treadmill_rs::util::human_duration")]
    pub supervisor_reconcile_interval: Duration,
    /// Minimum spacing between event-driven scheduling passes under sustained
    /// DB change notifications; `match_interval` remains the staleness ceiling.
    #[serde(
        with = "treadmill_rs::util::human_duration",
        default = "default_scheduler_event_debounce"
    )]
    pub scheduler_event_debounce: Duration,
    /// Minimum spacing between event-driven reconcile passes of a per-host
    /// worker; `supervisor_reconcile_interval` remains the staleness ceiling.
    #[serde(
        with = "treadmill_rs::util::human_duration",
        default = "default_supervisor_event_debounce"
    )]
    pub supervisor_event_debounce: Duration,
    /// Minimum spacing between change pings pushed to a client watch (SSE)
    /// channel under sustained DB change notifications.
    #[serde(
        with = "treadmill_rs::util::human_duration",
        default = "default_sse_event_debounce"
    )]
    pub sse_event_debounce: Duration,
    /// Interval between keepalive comments on a client watch (SSE) channel, to
    /// keep idle intermediaries from dropping the connection.
    #[serde(
        with = "treadmill_rs::util::human_duration",
        default = "default_sse_keepalive"
    )]
    pub sse_keepalive: Duration,
    /// How long a client watch (SSE) channel stays open before the server ends
    /// it and the client reconnects (re-authorizing). Applied with jitter so
    /// channels opened together do not all expire at once.
    #[serde(
        with = "treadmill_rs::util::human_duration",
        default = "default_sse_channel_ttl"
    )]
    pub sse_channel_ttl: Duration,
}

fn default_scheduler_event_debounce() -> Duration {
    Duration::from_millis(250)
}

fn default_supervisor_event_debounce() -> Duration {
    Duration::from_millis(100)
}

fn default_sse_event_debounce() -> Duration {
    Duration::from_millis(250)
}

fn default_sse_keepalive() -> Duration {
    Duration::from_secs(15)
}

fn default_sse_channel_ttl() -> Duration {
    Duration::from_secs(30 * 60)
}

fn figment(path: Option<&Path>) -> anyhow::Result<figment::Figment> {
    use figment::providers::{self, Format};
    let f = figment::Figment::new();

    let f = if let Some(p) = path {
        if !p.exists() {
            return Err(anyhow::anyhow!(
                "Specified configuration file '{}' does not exist",
                p.display()
            ));
        }

        f.merge(providers::Toml::file(p))
    } else {
        tracing::info!("No configuration file specified");
        f
    };

    Ok(f.merge(providers::Env::prefixed("TML_").split("__")))
}

/// Load the full configuration, including every secret.
pub fn load_configuration(path: Option<&Path>) -> anyhow::Result<SwitchboardConfig> {
    let config: SwitchboardConfig = figment(path)?
        .extract()
        .context("Failed to extract switchboard configuration")?;

    // Reject unusable CORS origins at startup rather than when the router
    // builds the header allowlist.
    for origin in &config.server.cors_allowed_origins {
        if origin != "*" {
            origin
                .parse::<http::HeaderValue>()
                .ok()
                .filter(|_| origin.parse::<http::Uri>().is_ok())
                .with_context(|| {
                    format!("invalid entry in server.cors_allowed_origins: {origin:?}")
                })?;
        }
    }

    Ok(config)
}

/// Load only the sections `swx manage` uses: the database, GitHub API base URL
/// handles. Doesn't need sections like the NATS config, which may contain
/// secrets not available in the config passed to the `manage` command.
pub fn load_manage_configuration(path: Option<&Path>) -> anyhow::Result<(DatabaseConfig, String)> {
    let f = figment(path)?;

    let database = f
        .extract_inner("database")
        .context("Failed to extract database configuration")?;

    let github_api = f
        .extract_inner::<String>("oauth.github.api_base_url")
        .unwrap_or_else(|_| default_github_api_base_url());

    Ok((database, github_api.trim_end_matches('/').to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> SwitchboardConfig {
        SwitchboardConfig {
            database: DatabaseConfig {
                host: "unused".to_string(),
                port: None,
                database: "unused".to_string(),
                user: "unused".to_string(),
                auth: None,
            },
            server: ServerConfig {
                bind_address: "127.0.0.1:8081".parse().unwrap(),
                trusted_proxy_headers: Vec::new(),
                cors_allowed_origins: Vec::new(),
            },
            service: ServiceConfig {
                current_tos_version: 1,
                default_token_timeout: chrono::TimeDelta::hours(1),
                default_job_lease: chrono::TimeDelta::hours(1),
                default_queue_timeout: chrono::TimeDelta::hours(1),
                match_interval: chrono::TimeDelta::seconds(1),
                host_liveness_timeout: chrono::TimeDelta::seconds(30),
                supervisor_ping_interval: Duration::from_secs(30),
                supervisor_pong_dead: Duration::from_secs(60),
                supervisor_reconcile_interval: Duration::from_secs(30),
                scheduler_event_debounce: Duration::from_millis(250),
                supervisor_event_debounce: Duration::from_millis(100),
                sse_event_debounce: Duration::from_millis(250),
                sse_keepalive: Duration::from_secs(15),
                sse_channel_ttl: Duration::from_secs(30 * 60),
            },
            oauth: OAuthConfig::default(),
            log_streaming: None,
            job_gateway: None,
            sentry: None,
        }
    }

    #[test]
    fn return_to_matches_allowlist_exactly() {
        let mut cfg = config();
        cfg.oauth.return_to_allowlist = vec!["https://console.example/auth/landing".to_string()];

        assert!(cfg.return_to_allowed("https://console.example/auth/landing"));
        // Exact match only: no prefix, origin, sub-path, or scheme laxness.
        assert!(!cfg.return_to_allowed("https://console.example/auth/landing/x"));
        assert!(!cfg.return_to_allowed("https://console.example/"));
        assert!(!cfg.return_to_allowed("http://console.example/auth/landing"));
        assert!(!cfg.return_to_allowed("https://console.example.evil/auth/landing"));
        assert!(!cfg.return_to_allowed(""));
    }

    #[test]
    fn empty_allowlist_allows_nothing() {
        let cfg = config();
        assert!(!cfg.return_to_allowed("https://console.example/auth/landing"));
    }
}
