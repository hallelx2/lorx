//! Mail through an SMTP server (a hosted mailbox such as Hostinger's). A minimal SMTP server
//! in the test records what it is sent.

use std::sync::{Arc, Mutex};

use lorx_server::{
    config::{SmtpConfig, SmtpSecurity},
    mail::{Email, Mailer, SmtpMailer},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

/// Speaks just enough SMTP to accept one message; returns its port and what it received.
async fn fake_smtp() -> (u16, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(String::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((conn, _)) = listener.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let (r, mut w) = conn.into_split();
                let mut lines = BufReader::new(r).lines();
                w.write_all(b"220 fake ESMTP\r\n").await.unwrap();
                let mut in_data = false;
                while let Ok(Some(line)) = lines.next_line().await {
                    log.lock().unwrap().push_str(&format!("{line}\n"));
                    if in_data {
                        if line == "." {
                            in_data = false;
                            w.write_all(b"250 queued\r\n").await.unwrap();
                        }
                        continue;
                    }
                    let upper = line.to_ascii_uppercase();
                    let reply: &[u8] = if upper.starts_with("EHLO") {
                        b"250-fake\r\n250 8BITMIME\r\n"
                    } else if upper.starts_with("DATA") {
                        in_data = true;
                        b"354 go ahead\r\n"
                    } else if upper.starts_with("QUIT") {
                        let _ = w.write_all(b"221 bye\r\n").await;
                        break;
                    } else {
                        b"250 ok\r\n"
                    };
                    w.write_all(reply).await.unwrap();
                }
            });
        }
    });
    (port, seen)
}

fn config(port: u16) -> SmtpConfig {
    SmtpConfig {
        host: "127.0.0.1".into(),
        port,
        username: String::new(),
        password: String::new(),
        security: Some(SmtpSecurity::None),
    }
}

#[tokio::test]
async fn sends_plain_and_html_mail_through_smtp() {
    let (port, seen) = fake_smtp().await;
    let mailer = SmtpMailer::new(&config(port), "Lorx <lorx@hallelx2.com>").unwrap();
    mailer.check().await.unwrap();
    mailer
        .send(Email {
            to: "anna@example.com".into(),
            subject: "123456 is your Lorx code".into(),
            text: "Your code is 123456.".into(),
            html: Some("<p>Your code is <b>123456</b>.</p>".into()),
        })
        .await
        .unwrap();
    let got = seen.lock().unwrap().clone();
    assert!(got.contains("MAIL FROM:<lorx@hallelx2.com>"), "{got}");
    assert!(got.contains("RCPT TO:<anna@example.com>"), "{got}");
    assert!(got.contains("Subject: 123456 is your Lorx code"), "{got}");
    assert!(got.contains("multipart/alternative"), "{got}");
    assert!(got.contains("Your code is 123456."), "{got}");
}

#[tokio::test]
async fn a_bad_from_address_is_refused_at_start() {
    assert!(SmtpMailer::new(&config(25), "not an address").is_err());
}

#[test]
fn the_password_never_shows_in_debug_output() {
    let mut c = config(465);
    c.password = "hunter2-secret".into();
    assert!(!format!("{c:?}").contains("hunter2-secret"));
}
