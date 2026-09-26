//! HAL-1597: contributions and activity from commits on default branches, change requests and
//! reviews, attributed by verified email and shown only where the viewer can read.

use std::time::Duration;

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use serde_json::{Value, json};

struct Repo {
    work: Git,
}

async fn repo(
    server: &TestServer,
    owner: &WebClient,
    user: &str,
    name: &str,
    visibility: &str,
) -> Repo {
    let res = owner
        .post(
            "/api/v1/repos",
            json!({ "name": name, "visibility": visibility }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let res = owner
        .post("/api/v1/user/tokens", json!({ "name": format!("git-{name}"), "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }))
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let work = Git::new(server.scratch().join(format!("{user}-{name}")));
    work.run(&["init", "-qb", "main"]);
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x:{secret}@"), 1)
        + &format!("/{user}/{name}.git");
    work.run(&["remote", "add", "origin", &url]);
    Repo { work }
}

impl Repo {
    /// A commit by `author` (`Name <email>`) dated `date` (ISO 8601 with its offset).
    fn commit(&self, file: &str, author: &str, date: &str, message: &str) -> String {
        std::fs::write(self.work.dir().join(file), format!("{message}\n")).unwrap();
        self.work.run(&["add", "-A"]);
        self.work.run(&[
            "commit",
            "-qm",
            message,
            &format!("--author={author}"),
            &format!("--date={date}"),
        ]);
        self.work.run(&["rev-parse", "HEAD"])
    }

    fn push(&self, args: &[&str]) {
        let mut all = vec!["push", "-q", "origin"];
        all.extend_from_slice(args);
        self.work.run(&all);
    }
}

const ANNA: &str = "Anna <anna@lorx.test>";
/// Anna's email written differently: still hers.
const ANNA_LOUD: &str = "Anna <ANNA@Lorx.Test>";
const STRANGER: &str = "Someone <someone@elsewhere.test>";

async fn get(web: &WebClient, path: &str) -> (u16, Value) {
    let res = web.get(path).await;
    let status = res.status().as_u16();
    (status, res.json().await.unwrap_or(Value::Null))
}

/// The contributions once the index has caught up with `commits` commits (it runs off the
/// event outbox, a moment after the push).
async fn contributions_with(web: &WebClient, user: &str, query: &str, commits: u64) -> Value {
    let mut last = Value::Null;
    for _ in 0..100 {
        let (status, c) = get(web, &format!("/api/v1/users/{user}/contributions{query}")).await;
        assert_eq!(status, 200, "{c}");
        if c["commits"] == commits {
            return c;
        }
        last = c;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the index never reached {commits} commits; last seen: {last}");
}

fn day(c: &Value, date: &str) -> u64 {
    c["days"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["date"] == date)
        .map_or(0, |d| d["count"].as_u64().unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn commits_on_default_branches_count_on_the_authors_own_day() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let app = repo(&server, &anna, "anna", "app", "public").await;
    let lib = repo(&server, &anna, "anna", "lib", "public").await;
    let range = "?from=2026-01-01&to=2026-09-30";

    // app: two commits on 1 March, one on the 2nd that is still the 1st in UTC (00:30 +02:00:
    // it counts on the author's day, the 2nd), and a stranger's.
    app.commit("a", ANNA, "2026-03-01T10:00:00+01:00", "first");
    app.commit("b", ANNA_LOUD, "2026-03-01T23:30:00+01:00", "second");
    app.commit("c", ANNA, "2026-03-02T00:30:00+02:00", "third");
    app.commit("d", STRANGER, "2026-03-03T12:00:00+00:00", "not anna's");
    app.push(&["main"]);
    // A branch that is not the default: not counted.
    app.work.run(&["switch", "-qc", "feature"]);
    app.commit("e", ANNA, "2026-03-04T12:00:00+00:00", "on a branch");
    app.push(&["feature"]);
    app.work.run(&["switch", "-q", "main"]);
    // lib: one later commit, so lib is the more recent repository.
    lib.commit("a", ANNA, "2026-04-10T09:00:00-07:00", "lib work");
    lib.push(&["main"]);

    let c = contributions_with(&anna, "anna", range, 4).await;
    assert_eq!((day(&c, "2026-03-01"), day(&c, "2026-03-02")), (2, 1));
    assert_eq!(day(&c, "2026-03-03"), 0, "a stranger's commit");
    assert_eq!(day(&c, "2026-03-04"), 0, "a commit off the default branch");
    assert_eq!(day(&c, "2026-04-10"), 1);
    assert_eq!(
        (c["total"].as_u64(), c["change_requests"].as_u64()),
        (Some(4), Some(0))
    );
    let repos: Vec<(&str, u64)> = c["repos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["full_name"].as_str().unwrap(),
                r["commits"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(repos, vec![("anna/lib", 1), ("anna/app", 3)]);

    // Signed out, the same public work shows.
    let c = contributions_with(&server.web(), "anna", range, 4).await;
    assert_eq!(c["repos"].as_array().unwrap().len(), 2);

    // A new commit on the default branch arrives by itself (only the new one is read).
    app.commit("f", ANNA, "2026-05-05T12:00:00+00:00", "fourth");
    app.push(&["main"]);
    let c = contributions_with(&anna, "anna", range, 5).await;
    assert_eq!(day(&c, "2026-05-05"), 1);
    assert_eq!(c["repos"][0]["full_name"], "anna/app");

    // Merging the branch into main brings its commit in (the merge itself is the test
    // harness's, not Anna's).
    app.work.run(&["merge", "-q", "--no-edit", "feature"]);
    app.push(&["main"]);
    let c = contributions_with(&anna, "anna", range, 6).await;
    assert_eq!(day(&c, "2026-03-04"), 1);

    // A force push that drops commits (back to the stranger's) drops them from the count too.
    app.work.run(&["reset", "-q", "--hard", "HEAD~2"]);
    app.push(&["--force", "main"]);
    let c = contributions_with(&anna, "anna", range, 4).await;
    // lib's one, and app's first three.
    assert_eq!(c["repos"][1]["commits"], 3);
    assert_eq!((day(&c, "2026-03-04"), day(&c, "2026-05-05")), (0, 0));

    // Ranges are checked.
    let (status, _) = get(
        &anna,
        "/api/v1/users/anna/contributions?from=2026-09-30&to=2026-01-01",
    )
    .await;
    assert_eq!(status, 422);
    let (status, _) = get(
        &anna,
        "/api/v1/users/anna/contributions?from=2024-01-01&to=2026-01-01",
    )
    .await;
    assert_eq!(status, 422);
    let (status, _) = get(&anna, "/api/v1/users/nobody/contributions").await;
    assert_eq!(status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn private_work_is_counted_only_for_those_who_can_see_it() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let open = repo(&server, &anna, "anna", "open", "public").await;
    let secret = repo(&server, &anna, "anna", "secret", "private").await;
    open.commit("a", ANNA, "2026-06-01T12:00:00+00:00", "public work");
    open.push(&["main"]);
    secret.commit("a", ANNA, "2026-06-02T12:00:00+00:00", "private work");
    secret.push(&["main"]);
    let range = "?from=2026-01-01&to=2026-09-30";

    let mine = contributions_with(&anna, "anna", range, 2).await;
    assert_eq!(mine["repos"].as_array().unwrap().len(), 2);

    let tomi = server.sign_up("tomi").await;
    for viewer in [&tomi, &server.web()] {
        let (_, c) = get(viewer, &format!("/api/v1/users/anna/contributions{range}")).await;
        assert_eq!(c["commits"], 1, "{c}");
        assert_eq!(day(&c, "2026-06-02"), 0);
        assert_eq!(c["repos"].as_array().unwrap().len(), 1);
        assert_eq!(c["repos"][0]["full_name"], "anna/open");
        let (_, a) = get(viewer, "/api/v1/users/anna/activity").await;
        let text = a.to_string();
        assert!(
            !text.contains("secret") && !text.contains("private work"),
            "{a}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn change_requests_and_reviews_count_and_the_feed_pages_without_repeats() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let app = repo(&server, &anna, "anna", "app", "public").await;
    // Three days of commits, two a day.
    for d in 1..=3 {
        app.commit(
            "a",
            ANNA,
            &format!("2026-07-0{d}T09:00:00+00:00"),
            &format!("day {d} morning"),
        );
        app.commit(
            "b",
            ANNA,
            &format!("2026-07-0{d}T17:00:00+00:00"),
            &format!("day {d} evening"),
        );
    }
    app.push(&["main"]);
    app.work.run(&["switch", "-qc", "feature"]);
    app.commit("c", ANNA, "2026-07-04T09:00:00+00:00", "a change");
    app.push(&["feature"]);
    let res = anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "feature", "title": "A change", "body": "" }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let res = anna
        .post(
            "/api/v1/repos/anna/app/crs/1/reviews",
            json!({ "verdict": "comment", "body": "Notes to self." }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());

    let today = chrono::Utc::now().date_naive();
    let c = contributions_with(&anna, "anna", &format!("?from=2026-01-01&to={today}"), 6).await;
    assert_eq!(
        (c["change_requests"].as_u64(), c["reviews"].as_u64()),
        (Some(1), Some(1))
    );
    assert_eq!(c["total"], 8);

    // The whole feed in one page: the review, the request, then a group per day.
    let (_, all) = get(&anna, "/api/v1/users/anna/activity?limit=50").await;
    let kinds: Vec<&str> = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "review",
            "change_request_opened",
            "commits",
            "commits",
            "commits"
        ]
    );
    assert_eq!(all["items"][2]["date"], "2026-07-03");
    assert_eq!(all["items"][2]["count"], 2);
    assert_eq!(all["items"][2]["commits"][0]["summary"], "day 3 evening");
    assert_eq!(all["next_before"], Value::Null);

    // A busier day across two repositories, their commits interleaved (enough that the feed
    // cannot read them all for one small page).
    let lib = repo(&server, &anna, "anna", "lib", "public").await;
    lib.commit("x", ANNA, "2026-08-01T00:00:00+00:00", "lib start");
    lib.push(&["main"]);
    app.work.run(&["switch", "-q", "main"]);
    for n in 0..15 {
        app.commit(
            "i",
            ANNA,
            &format!("2026-08-02T{:02}:10:00+00:00", n + 1),
            &format!("app {n}"),
        );
        lib.commit(
            "i",
            ANNA,
            &format!("2026-08-02T{:02}:40:00+00:00", n + 1),
            &format!("lib {n}"),
        );
    }
    app.push(&["main"]);
    lib.push(&["main"]);
    let c = contributions_with(&anna, "anna", &format!("?from=2026-01-01&to={today}"), 37).await;
    assert_eq!(c["commits"], 37);

    // One item at a time, to the end: every commit counted exactly once, every other item
    // exactly once, newest first throughout.
    let (_, all) = get(&anna, "/api/v1/users/anna/activity?limit=50").await;
    assert_eq!(all["next_before"], Value::Null);
    let others = |items: &[Value]| -> Vec<String> {
        items
            .iter()
            .filter(|i| i["kind"] != "commits")
            .map(|i| format!("{}#{}", i["kind"], i["number"]))
            .collect()
    };
    let commits_in = |items: &[Value]| -> u64 {
        items
            .iter()
            .filter(|i| i["kind"] == "commits")
            .map(|i| i["count"].as_u64().unwrap())
            .sum()
    };
    let all_items = all["items"].as_array().unwrap().clone();
    assert_eq!(commits_in(&all_items), 37);
    let mut paged: Vec<Value> = Vec::new();
    let mut before: Option<String> = None;
    for _ in 0..200 {
        let q = match &before {
            Some(b) => format!("?limit=1&before={}", urlencode(b)),
            None => "?limit=1".to_owned(),
        };
        let (status, page) = get(&anna, &format!("/api/v1/users/anna/activity{q}")).await;
        assert_eq!(status, 200, "{page}");
        paged.extend(page["items"].as_array().unwrap().iter().cloned());
        match page["next_before"].as_str() {
            Some(b) => before = Some(b.to_owned()),
            None => break,
        }
    }
    assert_eq!(commits_in(&paged), 37, "every commit exactly once");
    assert_eq!(others(&paged), others(&all_items));
    let times: Vec<&str> = paged.iter().map(|i| i["at"].as_str().unwrap()).collect();
    assert!(
        times.windows(2).all(|w| w[0] >= w[1]),
        "newest first: {times:?}"
    );
}

fn urlencode(s: &str) -> String {
    s.replace('+', "%2B").replace(':', "%3A")
}
