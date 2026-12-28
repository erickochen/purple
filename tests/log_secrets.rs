//! The log at trace level: what an HTTP request leaves in it and who can
//! read the file. One test, because a process has one logger.

use std::io::{Read, Write};
use std::net::TcpListener;

use purple_ssh::logging;
use purple_ssh::runtime::env::Env;

/// Sixteen bytes of this fill a whole row of a byte dump, wherever the
/// token starts.
const TOKEN: &str = "ZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQ";
const ROW_OF_TOKEN: [&str; 2] = ["ZQZQZQZQZQZQZQZQ", "QZQZQZQZQZQZQZQZ"];
const REQUEST_BUFFER_BYTES: usize = 4096;
const OWN_TRACE_LINE: &str = "trace line of purple itself";

/// Answers one request with the token in the body and returns the port.
fn serve_once() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; REQUEST_BUFFER_BYTES];
        let _ = stream.read(&mut buf);
        let body = format!("{{\"token\":\"{TOKEN}\"}}");
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(format!("{head}{body}").as_bytes());
    });
    port
}

#[test]
fn trace_log_holds_no_token_and_is_private() {
    let home = tempfile::tempdir().unwrap();
    let env = Env::for_test(home.path()).with_var("PURPLE_LOG", "trace");
    let log_file = env.paths().unwrap().log_file();

    // A log from an older version, readable by everyone.
    std::fs::create_dir_all(log_file.parent().unwrap()).unwrap();
    let old_log = purple_ssh::fs_util::backup_path(&log_file);
    std::fs::write(&log_file, "").unwrap();
    std::fs::write(&old_log, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for file in [&log_file, &old_log] {
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
    }

    logging::init(false, false, &env);

    let port = serve_once();
    let url = format!("http://127.0.0.1:{port}/api/servers?token={TOKEN}");
    // No proxy, so a proxy variable on the host cannot reroute the request.
    let agent: ureq::Agent = ureq::Agent::config_builder().proxy(None).build().into();
    let response = agent
        .get(&url)
        .header("Authorization", &format!("Bearer {TOKEN}"))
        .call();
    let answer = response.unwrap().body_mut().read_to_string().unwrap();
    assert!(answer.contains(TOKEN));
    log::trace!(target: "purple_ssh::providers", "[purple] {OWN_TRACE_LINE}");
    log::logger().flush();

    let body = std::fs::read_to_string(&log_file).unwrap();
    // The request itself is in the log, so the check below looks at real lines.
    assert!(body.contains("127.0.0.1"), "{body}");
    assert!(body.contains(OWN_TRACE_LINE), "{body}");
    for row in ROW_OF_TOKEN {
        assert!(!body.contains(row), "token found in the log:\n{body}");
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for file in [&log_file, &old_log] {
            let mode = std::fs::metadata(file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{}", file.display());
        }
    }
}
