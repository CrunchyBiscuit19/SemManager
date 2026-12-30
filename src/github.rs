//! Creates repos on GitHub with the sign-in Git already has. The sign-in is never saved or shown.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

type Result<T> = std::result::Result<T, String>;

const API: &str = "https://api.github.com";

/// Creates an empty repo on the user's own account and returns its link.
pub fn create(name: &str, private: bool) -> Result<String> {
    if let Some(p) = problem(name) {
        return Err(p);
    }
    // Opens Git's sign-in window if there is no saved sign-in.
    let ask = "protocol=https\nhost=github.com\n\n";
    let login = run(Command::new("git").args(["credential", "fill"]).env("GIT_TERMINAL_PROMPT", "0"), ask)
        .map_err(|_| "GitHub sign-in did not finish".to_owned())?;
    let token = login.lines().find_map(|l| l.strip_prefix("password=")).unwrap_or_default();
    let (status, body) = post(API, token, name, private)?;
    // Tells Git whether the sign-in worked, so it is remembered or forgotten.
    let verdict = match status {
        201 => Some("approve"),
        401 => Some("reject"),
        _ => None,
    };
    if let Some(v) = verdict {
        let _ = run(Command::new("git").args(["credential", v]), &format!("{}\n\n", login.trim_end()));
    }
    read_answer(status, &body, name)
}

/// GitHub silently changes names it does not like, so they are refused here instead.
pub fn problem(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("Enter a name".into());
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Some("Use only letters, digits, - _ and .".into());
    }
    if name.len() > 100 || name.to_lowercase().ends_with(".git") {
        return Some("GitHub does not accept this name".into());
    }
    crate::naming::problem(name)
}

fn post(api: &str, token: &str, name: &str, private: bool) -> Result<(u16, String)> {
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_graphic() && !"\"\\".contains(c)) {
        return Err("Git has no usable GitHub sign-in".into());
    }
    let body = json!({ "name": name, "private": private }).to_string().replace('"', "\\\"");
    // Given through stdin, because other programs can read a command line.
    let config = format!(
        "url = \"{api}/user/repos\"\nheader = \"Authorization: Bearer {token}\"\n\
         header = \"Accept: application/vnd.github+json\"\nheader = \"Content-Type: application/json\"\n\
         user-agent = \"SemManager\"\ndata = \"{body}\"\nwrite-out = \"\\n%{{http_code}}\"\n"
    );
    let out = run(Command::new("curl").args(["-q", "-sS", "--max-time", "60", "-K", "-"]), &config)
        .map_err(|e| format!("GitHub could not be reached: {e}"))?;
    let (body, status) = out.trim_end().rsplit_once('\n').ok_or("GitHub sent no answer")?;
    Ok((status.parse().map_err(|_| "GitHub sent no answer")?, body.to_owned()))
}

fn read_answer(status: u16, body: &str, name: &str) -> Result<String> {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    match status {
        201 => {
            let url = v["clone_url"].as_str().ok_or("The repo was created, but GitHub sent no link")?;
            Ok(url.to_owned())
        }
        401 => Err("GitHub refused the saved sign-in. Try again to sign in anew".into()),
        403 | 404 => Err("Git's GitHub sign-in is not allowed to create repos".into()),
        422 if body.contains("already exists") => Err(format!("You already have a GitHub repo called {name}")),
        _ => Err(format!("GitHub said: {} ({status})", v["message"].as_str().unwrap_or("no reason given"))),
    }
}

fn run(c: &mut Command, input: &str) -> Result<String> {
    crate::repos::no_window(c);
    let mut child = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;

    /// Answers one request like GitHub would. Returns the answer and what was sent.
    fn exchange(status: &str, answer: &str, private: bool) -> (Result<String>, String) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", server.local_addr().unwrap());
        let reply = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
        server.set_nonblocking(true).unwrap();
        let seen = std::thread::spawn(move || {
            // Gives up after a while, so a request that never comes fails instead of hanging.
            let mut s = (0..500).find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                server.accept().ok()
            })?.0;
            s.set_nonblocking(false).unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let (mut got, mut buffer) = (String::new(), [0; 4096]);
            while !got.contains('}') {
                match s.read(&mut buffer) {
                    Ok(n) if n > 0 => got += &String::from_utf8_lossy(&buffer[..n]),
                    _ => break,
                }
            }
            s.write_all(reply.as_bytes()).unwrap();
            Some(got)
        });
        let result = post(&api, "test-token", "lab-1", private).and_then(|(s, b)| read_answer(s, &b, "lab-1"));
        (result, seen.join().unwrap().unwrap_or_default())
    }

    #[test]
    fn asks_github_for_the_repo() {
        let answer = r#"{"clone_url":"https://github.com/me/lab-1.git"}"#;
        let (result, sent) = exchange("201 Created", answer, true);
        assert_eq!(result.unwrap(), "https://github.com/me/lab-1.git");
        assert!(sent.starts_with("POST /user/repos "), "{sent}");
        assert!(sent.contains("Authorization: Bearer test-token"));
        assert!(sent.contains(r#"{"name":"lab-1","private":true}"#), "{sent}");
        assert!(exchange("201 Created", answer, false).1.contains(r#""private":false"#));
    }

    #[test]
    fn refusals_are_explained() {
        let taken = r#"{"message":"Repository creation failed.","errors":[{"message":"name already exists on this account"}]}"#;
        for (status, answer, want) in [
            ("422 Unprocessable Entity", taken, "already have"),
            ("401 Unauthorized", "{}", "sign-in"),
            ("403 Forbidden", "{}", "not allowed"),
            ("500 Oops", r#"{"message":"down"}"#, "down (500)"),
        ] {
            let e = exchange(status, answer, true).0.unwrap_err();
            assert!(e.contains(want), "{e}");
        }
        assert!(post("http://127.0.0.1:1", "t", "x", true).unwrap_err().contains("reached"));
    }

    #[test]
    fn names_github_would_change_are_refused() {
        for bad in ["", "my repo", "a/b", "é", "x.git", "..", "con"] {
            assert!(problem(bad).is_some(), "{bad}");
        }
        assert!(problem("cs3230-assignment_1.0").is_none());
    }
}
