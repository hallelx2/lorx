//! Integration-test harness: a real `lorx` server on a free port, a throwaway data directory,
//! a throwaway database, captured email, and helpers to drive real `git` against it.
//!
//! ```no_run
//! # async fn t() {
//! let server = lorx_testkit::TestServer::start().await;
//! let res = server.http().get(server.url("/api/v1/health")).send().await.unwrap();
//! assert!(res.status().is_success());
//! # }
//! ```
//!
//! Database: SQLite in the temp directory by default. Set `LORX_TEST_PG_URL` to an admin
//! connection URL (e.g. `postgres://postgres:postgres@localhost:5432/postgres`) and every server
//! gets its own freshly created Postgres database instead, dropped when the server is.

mod git;
pub mod github;
mod web;

use std::{net::SocketAddr, path::Path, sync::Once};

use axum::Router;
use lorx_server::{AppState, BuildOptions, Config, mail::MemoryMailer};
use tempfile::TempDir;
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};

pub use git::{Git, require_git};
pub use github::{GitHubUser, MockGitHub};
pub use web::WebClient;

/// The password [`TestServer::sign_up`] gives every account.
pub const TEST_PASSWORD: &str = "a sensible passphrase";

/// The Postgres admin URL, when the Postgres side of the test matrix is on.
pub fn postgres_admin_url() -> Option<String> {
    std::env::var("LORX_TEST_PG_URL")
        .ok()
        .filter(|s| !s.is_empty())
}

fn init_tracing() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("RUST_LOG").is_some() {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
                .with_test_writer()
                .try_init();
        }
    });
}

#[derive(Default)]
#[allow(clippy::type_complexity)]
pub struct Builder {
    extra_api_routes: Option<Router<AppState>>,
    extra_routes: Option<Router<AppState>>,
    request_timeout_ms: Option<u64>,
    configure: Vec<Box<dyn FnOnce(&mut Config) + Send>>,
    mailer: Option<std::sync::Arc<dyn lorx_server::mail::Mailer>>,
}

impl Builder {
    /// Adds routes under `/api/v1`, with every layer the real API routes have (timeout included).
    pub fn api_routes(mut self, routes: Router<AppState>) -> Self {
        self.extra_api_routes = Some(routes);
        self
    }

    /// Adds routes at the root, outside `/api/v1` (no request timeout).
    pub fn routes(mut self, routes: Router<AppState>) -> Self {
        self.extra_routes = Some(routes);
        self
    }

    /// Sends the server's mail somewhere else than `TestServer::mail` (e.g. a failing mailer).
    pub fn mailer(mut self, m: std::sync::Arc<dyn lorx_server::mail::Mailer>) -> Self {
        self.mailer = Some(m);
        self
    }

    /// Adjusts the server's config before it starts (short expiry windows, feature switches).
    pub fn configure(mut self, f: impl FnOnce(&mut Config) + Send + 'static) -> Self {
        self.configure.push(Box::new(f));
        self
    }

    pub fn request_timeout_ms(mut self, ms: u64) -> Self {
        self.request_timeout_ms = Some(ms);
        self
    }

    pub async fn start(self) -> TestServer {
        init_tracing();
        let dir = tempfile::tempdir().expect("temp dir");
        let pg = match postgres_admin_url() {
            Some(admin) => Some(PgDatabase::create(&admin).await),
            None => None,
        };
        // The port first, so the server knows its own address (OAuth redirects, clone URLs).
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind a free port");
        let addr = listener.local_addr().expect("local addr");
        let mut config = Config {
            data_dir: dir.path().join("data"),
            public_url: Some(format!("http://{addr}")),
            ..Config::default()
        };
        if let Some(pg) = &pg {
            config.database_url = Some(pg.url.clone());
        }
        if let Some(ms) = self.request_timeout_ms {
            config.request_timeout_ms = ms;
        }
        // Tests never call out to the breached-password service.
        config.auth.breach_check = false;
        for f in self.configure {
            f(&mut config);
        }
        let mail = MemoryMailer::default();
        let app = lorx_server::build(
            config,
            BuildOptions {
                mailer: Some(
                    self.mailer
                        .unwrap_or_else(|| std::sync::Arc::new(mail.clone())),
                ),
                extra_api_routes: self.extra_api_routes,
                extra_routes: self.extra_routes,
            },
        )
        .await
        .expect("server builds");
        let state = app.state.clone();

        let (tx, rx) = oneshot::channel::<()>();
        let handle = tokio::spawn(async move {
            lorx_server::serve(listener, app, async {
                let _ = rx.await;
            })
            .await
            .expect("server runs");
        });
        TestServer {
            addr,
            mail,
            state,
            shutdown: Some(tx),
            handle: Some(handle),
            pg,
            dir,
        }
    }
}

/// A running server. Stops, and removes its storage, when dropped.
pub struct TestServer {
    addr: SocketAddr,
    pub mail: MemoryMailer,
    pub state: AppState,
    shutdown: Option<oneshot::Sender<()>>,
    handle: Option<JoinHandle<()>>,
    pg: Option<PgDatabase>,
    dir: TempDir,
}

impl TestServer {
    pub async fn start() -> Self {
        Builder::default().start().await
    }

    pub fn builder() -> Builder {
        Builder::default()
    }

    /// `http://127.0.0.1:<port>`
    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url(), path)
    }

    /// A browser: keeps cookies and sends the CSRF header on unsafe requests.
    pub fn web(&self) -> WebClient {
        WebClient::new(self.base_url())
    }

    /// Signs up and verifies `username` (email `<username>@lorx.test`, password
    /// [`TEST_PASSWORD`]) and returns the signed-in browser.
    pub async fn sign_up(&self, username: &str) -> WebClient {
        let web = self.web();
        let email = format!("{username}@lorx.test");
        let res = web
            .post(
                "/api/v1/auth/signup",
                serde_json::json!({ "kind": "personal", "name": username, "username": username, "email": email,
                                    "password": TEST_PASSWORD, "plan": "self", "accept_terms": true }),
            )
            .await;
        assert_eq!(
            res.status(),
            202,
            "sign up {username}: {}",
            res.text().await.unwrap_or_default()
        );
        let mail = self
            .mail
            .wait_for(&email, std::time::Duration::from_secs(5), |m| {
                m.subject.contains("is your Lorx code")
            })
            .await
            .expect("sign-up code");
        let code: String = mail.subject.chars().take(6).collect();
        let res = web
            .post(
                "/api/v1/auth/verify-email",
                serde_json::json!({ "email": email, "code": code }),
            )
            .await;
        assert_eq!(
            res.status(),
            200,
            "verify {username}: {}",
            res.text().await.unwrap_or_default()
        );
        web
    }

    /// An HTTP client that keeps cookies, as a browser would.
    pub fn http(&self) -> reqwest::Client {
        reqwest::Client::builder()
            .cookie_store(true)
            .build()
            .expect("http client")
    }

    /// A scratch directory next to the server's data, for working copies.
    pub fn scratch(&self) -> &Path {
        self.dir.path()
    }

    /// Which database this server runs on.
    pub fn backend(&self) -> lorx_db::Backend {
        self.state.store.backend()
    }

    /// Stops the server and waits for it to finish in-flight requests.
    pub async fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(h) = self.handle.take() {
            let _ = h.await;
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(h) = self.handle.take() {
            h.abort();
        }
        // `pg` drops after this and removes the database.
        let _ = &self.pg;
    }
}

/// A Postgres database created for one test server and dropped with it.
struct PgDatabase {
    admin: String,
    name: String,
    url: String,
}

impl PgDatabase {
    async fn create(admin: &str) -> Self {
        let name = format!("lorx_test_{}", lorx_db::new_id().to_lowercase());
        lorx_db::admin::create_database(admin, &name)
            .await
            .expect("create test database");
        let url = lorx_db::admin::database_url(admin, &name);
        Self {
            admin: admin.to_owned(),
            name,
            url,
        }
    }
}

impl Drop for PgDatabase {
    fn drop(&mut self) {
        let (admin, name) = (self.admin.clone(), self.name.clone());
        // Drop runs outside async; use a short-lived runtime on its own thread.
        let _ = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            rt.block_on(async {
                if let Err(e) = lorx_db::admin::drop_database(&admin, &name).await {
                    eprintln!("lorx-testkit: could not drop {name}: {e}");
                }
            });
        })
        .join();
    }
}
