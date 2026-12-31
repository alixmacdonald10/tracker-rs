//! Gets the records of a day from Space-Track, with one request that logs in and asks.

use std::{path::Path, time::Duration};

use secrecy::{ExposeSecret, SecretString};

use crate::{
    CatalogueError, Day,
    cache::{MAX_BYTES, save},
    read,
};

const USER_VARIABLE: &str = "SPACETRACK_USER";
const PASSWORD_VARIABLE: &str = "SPACETRACK_PASSWORD";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The most that one download can take, from the start to the last byte.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(120);
/// Elements are taken from this many days before and after the day of the images.
const DAYS_EACH_SIDE: f64 = 5.0;

/// The login of a Space-Track account. Its debug text holds neither part.
#[derive(Debug)]
pub struct Login {
    user: SecretString,
    password: SecretString,
}

impl Login {
    /// The login in `SPACETRACK_USER` and `SPACETRACK_PASSWORD`, as `variable` reads them.
    ///
    /// # Errors
    /// Returns [`CatalogueError::NoLogin`] when one of the two is not set or is empty.
    pub fn from_variables(
        variable: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, CatalogueError> {
        let secret = |name| {
            variable(name)
                .filter(|value| !value.is_empty())
                .map(SecretString::from)
                .ok_or(CatalogueError::NoLogin)
        };
        Ok(Self {
            user: secret(USER_VARIABLE)?,
            password: secret(PASSWORD_VARIABLE)?,
        })
    }
}

/// Where to ask, and what to accept.
struct Service {
    address: String,
    https_only: bool,
    timeout: Duration,
    most_bytes: u64,
}

impl Service {
    fn space_track() -> Self {
        Self {
            address: "https://www.space-track.org".to_owned(),
            https_only: true,
            timeout: TOTAL_TIMEOUT,
            most_bytes: MAX_BYTES,
        }
    }

    fn download(&self, login: &Login, day: Day, folder: &Path) -> Result<(), CatalogueError> {
        save(folder, day, &self.ask(login, day)?)
    }

    /// The element sets around `day` of each object that turns less than four times a day.
    fn ask(&self, login: &Login, day: Day) -> Result<String, CatalogueError> {
        let address = &self.address;
        let from = day.plus(-DAYS_EACH_SIDE);
        // The end of the range is the start of the day that it names.
        let to = day.plus(DAYS_EACH_SIDE + 1.0);
        let query = format!(
            "{address}/basicspacedata/query/class/gp_history/EPOCH/{from}--{to}\
             /MEAN_MOTION/<4/orderby/NORAD_CAT_ID,EPOCH/format/3le"
        );
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(self.timeout))
            // The password goes to this address and no other.
            .max_redirects(0)
            .https_only(self.https_only)
            .build()
            .into();
        let mut reply = agent
            .post(format!("{address}/ajaxauth/login"))
            .send_form([
                ("identity", login.user.expose_secret()),
                ("password", login.password.expose_secret()),
                ("query", query.as_str()),
            ])
            .map_err(failed)?;
        if reply.status() != 200 {
            return Err(CatalogueError::Status(reply.status().as_u16()));
        }
        let text = reply
            .body_mut()
            .with_config()
            .limit(self.most_bytes)
            .read_to_string()
            .map_err(failed)?;
        check(text, day)
    }
}

fn failed(cause: ureq::Error) -> CatalogueError {
    match cause {
        ureq::Error::StatusCode(401) => CatalogueError::LoginRefused,
        ureq::Error::StatusCode(status) => CatalogueError::Status(status),
        ureq::Error::BodyExceedsLimit(_) => CatalogueError::BadReply,
        other => CatalogueError::Request(Box::new(other)),
    }
}

/// The reply, when it holds element sets.
fn check(text: String, day: Day) -> Result<String, CatalogueError> {
    // Space-Track refuses a login with status 200 and this text.
    if text.contains("\"Login\":\"Failed\"") {
        return Err(CatalogueError::LoginRefused);
    }
    if text.trim().is_empty() {
        return Err(CatalogueError::NoRecords(day));
    }
    if read(&text).is_empty() {
        return Err(CatalogueError::BadReply);
    }
    Ok(text)
}

/// Downloads the element sets around `day` of the objects in high orbits, and saves them in
/// `folder`. It asks once, so the caller decides whether to try again.
///
/// # Errors
/// Returns a [`CatalogueError`] when Space-Track cannot be reached, refuses the login or has no
/// records, or when the records cannot be written.
pub fn download(login: &Login, day: Day, folder: &Path) -> Result<(), CatalogueError> {
    Service::space_track().download(login, day, folder)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        thread,
    };

    use rstest::rstest;
    use tracker_orbit::Instant;

    use super::*;
    use crate::{ErrorCode, load, made_up_elements::three_lines};

    const USER: &str = "someone@made-up.example";
    /// It holds the characters that would split a form that is joined by hand.
    const PASSWORD: &str = "made&up=pass word";

    /// A server on this machine that answers one request.
    struct Fake {
        service: Service,
        /// The request, when one arrived.
        asked: mpsc::Receiver<String>,
        /// The connection stays open until this is dropped.
        _open: mpsc::Sender<()>,
    }

    /// Answers one request with `reply`, or with nothing when it is empty.
    fn serve(reply: String) -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (sent, asked) = mpsc::channel();
        let (open, done) = mpsc::channel::<()>();
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut stream = BufReader::new(stream);
            let (mut request, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                stream.read_line(&mut line).unwrap();
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap();
                }
                request.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            request.push_str(&String::from_utf8(body).unwrap());
            sent.send(request).unwrap();
            if reply.is_empty() {
                // It ends when the test drops the sender.
                let _ = done.recv();
            } else {
                // The client can stop reading a reply that is too long.
                let _ = stream.get_mut().write_all(reply.as_bytes());
            }
        });
        let service = Service {
            address,
            https_only: false,
            timeout: Duration::from_secs(20),
            most_bytes: 10_000,
        };
        Fake {
            service,
            asked,
            _open: open,
        }
    }

    fn reply(status: &str, body: &str) -> String {
        let length = body.len();
        format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}")
    }

    fn login() -> Login {
        Login::from_variables(|name| match name {
            "SPACETRACK_USER" => Some(USER.to_owned()),
            "SPACETRACK_PASSWORD" => Some(PASSWORD.to_owned()),
            _ => None,
        })
        .unwrap()
    }

    fn day() -> Day {
        Day::of(Instant::from_datetime(2030, 1, 2, 3, 0, 0.0).unwrap())
    }

    fn records() -> String {
        three_lines(
            3,
            Instant::from_datetime(2030, 1, 2, 3, 0, 0.0).unwrap(),
            1.0,
            0.0,
        )
    }

    /// The value of `field` in a form, with its escapes undone.
    fn field(request: &str, field: &str) -> String {
        let form = request.rsplit("\r\n").next().unwrap();
        let value = form
            .split('&')
            .find_map(|pair| pair.strip_prefix(&format!("{field}=")))
            .unwrap();
        let mut bytes = value.bytes();
        let mut text = Vec::new();
        while let Some(byte) = bytes.next() {
            text.push(match byte {
                b'+' => b' ',
                b'%' => {
                    let hex = [bytes.next().unwrap(), bytes.next().unwrap()];
                    u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap()
                }
                other => other,
            });
        }
        String::from_utf8(text).unwrap()
    }

    #[test]
    fn logs_in_and_asks_for_the_days_around_the_images_in_one_request() {
        let fake = serve(reply("200 OK", &records()));

        let text = fake.service.ask(&login(), day()).unwrap();

        assert_eq!(text, records());
        let request = fake.asked.recv().unwrap();
        assert!(
            request.starts_with("POST /ajaxauth/login HTTP/1.1\r\n"),
            "{request}"
        );
        assert_eq!(field(&request, "identity"), USER);
        assert_eq!(field(&request, "password"), PASSWORD);
        let address = &fake.service.address;
        assert_eq!(
            field(&request, "query"),
            format!(
                "{address}/basicspacedata/query/class/gp_history/EPOCH/2029-12-28--2030-01-08\
                 /MEAN_MOTION/<4/orderby/NORAD_CAT_ID,EPOCH/format/3le"
            )
        );
    }

    #[rstest]
    #[case::a_refused_login("200 OK", "{\"Login\":\"Failed\"}", ErrorCode::LoginRefused)]
    #[case::not_allowed("401 Unauthorized", "", ErrorCode::LoginRefused)]
    #[case::too_many_requests("429 Too Many Requests", "", ErrorCode::Status)]
    #[case::a_failure("500 Internal Server Error", "", ErrorCode::Status)]
    #[case::nothing_for_that_day("200 OK", "", ErrorCode::NoRecords)]
    #[case::only_blank_lines("200 OK", "\r\n\r\n", ErrorCode::NoRecords)]
    #[case::a_page("200 OK", "<html>busy</html>", ErrorCode::BadReply)]
    fn says_why_there_are_no_records(
        #[case] status: &str,
        #[case] body: &str,
        #[case] code: ErrorCode,
    ) {
        let fake = serve(reply(status, body));

        let error = fake.service.ask(&login(), day()).unwrap_err();

        assert_eq!(error.code(), code, "{error:?}");
        let said = format!("{error} {error:?}");
        assert!(!said.contains("made&up") && !said.contains(USER), "{said}");
    }

    #[rstest]
    #[case::records("200 OK", records(), Some(1))]
    #[case::a_refused_login("200 OK", "{\"Login\":\"Failed\"}".to_owned(), None)]
    fn saves_only_records(
        #[case] status: &str,
        #[case] body: String,
        #[case] saved: Option<usize>,
    ) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("tracker-download-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let fake = serve(reply(status, &body));

        let result = fake.service.download(&login(), day(), &folder);
        let kept = load(&folder, day()).unwrap().map(|objects| objects.len());
        // Nothing is made for a refused login, so there may be no folder to remove.
        let _ = std::fs::remove_dir_all(&folder);

        assert_eq!(result.is_ok(), saved.is_some(), "{result:?}");
        assert_eq!(kept, saved);
    }

    #[test]
    fn does_not_send_the_password_on_to_another_address() {
        let other = serve(reply("200 OK", &records()));
        let to = format!("{}/ajaxauth/login", other.service.address);
        let fake = serve(format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n"
        ));

        let error = fake.service.ask(&login(), day()).unwrap_err();

        assert!(matches!(error, CatalogueError::Status(307)), "{error:?}");
        assert!(other.asked.try_recv().is_err());
    }

    #[test]
    fn does_not_send_the_password_without_encryption() {
        let mut fake = serve(reply("200 OK", &records()));
        fake.service.https_only = true;

        let error = fake.service.ask(&login(), day()).unwrap_err();

        assert_eq!(error.code(), ErrorCode::Request);
        assert!(fake.asked.try_recv().is_err());
    }

    #[test]
    fn the_real_service_is_asked_with_encryption_and_limits() {
        let service = Service::space_track();

        assert_eq!(service.address, "https://www.space-track.org");
        assert!(service.https_only);
        assert_eq!(service.timeout, Duration::from_secs(120));
        assert_eq!(service.most_bytes, 64 * 1024 * 1024);
    }

    #[test]
    fn gives_up_on_a_service_that_does_not_answer() {
        let mut fake = serve(String::new());
        fake.service.timeout = Duration::from_millis(300);

        let error = fake.service.ask(&login(), day()).unwrap_err();

        assert_eq!(error.code(), ErrorCode::Request, "{error:?}");
    }

    #[rstest]
    #[case::at_the_limit(0, None)]
    #[case::past_it(1, Some(ErrorCode::BadReply))]
    fn refuses_a_reply_that_is_too_long(#[case] more: usize, #[case] refused: Option<ErrorCode>) {
        let body = records();
        let mut fake = serve(reply("200 OK", &body));
        fake.service.most_bytes = (body.len() - more) as u64;

        let result = fake.service.ask(&login(), day());

        assert_eq!(result.err().map(|error| error.code()), refused);
    }

    #[rstest]
    #[case::no_user(None, Some("p"))]
    #[case::no_password(Some("u"), None)]
    #[case::empty_user(Some(""), Some("p"))]
    #[case::empty_password(Some("u"), Some(""))]
    fn needs_both_parts_of_a_login(#[case] user: Option<&str>, #[case] password: Option<&str>) {
        let login = Login::from_variables(|name| {
            let value = if name.ends_with("USER") {
                user
            } else {
                password
            };
            value.map(str::to_owned)
        });

        assert_eq!(login.unwrap_err().code(), ErrorCode::NoLogin);
    }

    #[test]
    fn the_debug_text_of_a_login_hides_both_parts() {
        let shown = format!("{:?}", login());

        assert!(!shown.contains("made") && !shown.contains(USER), "{shown}");
    }
}
