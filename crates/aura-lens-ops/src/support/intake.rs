//! Optional private reporting. No discovery, automatic upload, redirects or retries.
use reqwest::{Client, StatusCode, Url};
use serde_json::Value;
use std::{sync::LazyLock, time::Duration};

const MAX_BYTES: usize = 64 * 1024;
static POLICY: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../support-intake/policy.json"))
        .expect("invalid private support policy")
});
const INVALID: &str =
    "This report contains unrecognized fields. Save it locally or omit optional checks.";
const UNCONFIRMED: &str = "No confirmation received. Keep your support code to retry this exact report or request deletion.";

fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn revision(s: &str) -> bool {
    hex(s.strip_suffix("-dirty").unwrap_or(s), 12)
}

// Lens and the independent server consume the same closed field policy.
fn allowed(rule: &Value, v: &Value) -> bool {
    if let Some(choices) = rule.as_array() {
        return choices.contains(v);
    }
    if let Some(sub) = rule.get("nullable") {
        return v.is_null() || allowed(sub, v);
    }
    if let Some(max) = rule.get("max_items").and_then(Value::as_u64) {
        return v
            .as_array()
            .is_some_and(|a| a.len() as u64 <= max && a.iter().all(|e| allowed(&rule["item"], e)));
    }
    if let Some(fields) = rule.as_object() {
        return v.as_object().is_some_and(|obj| {
            obj.len() == fields.len()
                && fields
                    .iter()
                    .all(|(k, r)| obj.get(k).is_some_and(|val| allowed(r, val)))
        });
    }
    let s = v.as_str().unwrap_or_default();
    match rule.as_str() {
        Some("boolean") => v.is_boolean(),
        Some("count") => v.as_u64().is_some_and(|n| n <= 131072),
        Some("millis") => v.as_u64().is_some_and(|n| n <= 86_400_000),
        Some("version") => {
            s.split('.').count() == 3
                && s.split('.')
                    .all(|f| (1..=4).contains(&f.len()) && f.bytes().all(|b| b.is_ascii_digit()))
        }
        Some("revision") => s == "unknown" || revision(s),
        Some("arm") => s
            .split_once('@')
            .is_some_and(|(source, hash)| revision(source) && hex(hash, 12)),
        Some("probe") => {
            s.len() == 9
                && s.is_ascii()
                && s.starts_with("D1-")
                && s.as_bytes()[3] <= b'3'
                && s.as_bytes()[6] == b'-'
                && s[3..6]
                    .bytes()
                    .chain(s[7..].bytes())
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase())
        }
        _ => false,
    }
}

pub fn preview(report: &str) -> Result<String, String> {
    if report.len() > MAX_BYTES {
        return Err(INVALID.into());
    }
    let mut data: Value = serde_json::from_str(report).map_err(|_| INVALID)?;
    data.as_object_mut()
        .ok_or(INVALID)?
        .remove("user_description");
    if !allowed(&POLICY, &data) {
        return Err(INVALID.into());
    }
    let json = serde_json::to_string_pretty(&data).map_err(|_| INVALID)?;
    if json.len() > MAX_BYTES {
        return Err(INVALID.into());
    }
    Ok(json)
}

fn origin(setting: &str) -> Option<Url> {
    let parsed = Url::parse(setting).ok()?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || parsed.path() != "/"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || setting.trim_end_matches('/') != parsed.origin().ascii_serialization()
    {
        return None;
    }
    Some(parsed)
}

pub fn destination() -> Option<String> {
    let setting = std::env::var("AURA_SUPPORT_ORIGIN").ok()?;
    Some(origin(&setting)?.origin().ascii_serialization())
}

fn client() -> reqwest::ClientBuilder {
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
}

pub async fn exchange(
    shown: &str,
    code: String,
    report: Option<String>,
    confirmed: bool,
) -> Result<Option<String>, String> {
    let origin = destination()
        .filter(|v| v == shown)
        .ok_or("Private support is disabled or its address changed. Review again.")?;
    let client = client()
        .build()
        .map_err(|_| "Secure support connection unavailable.")?;
    request(&client, &origin, &code, report, confirmed).await
}

async fn request(
    client: &Client,
    shown: &str,
    code: &str,
    report: Option<String>,
    confirmed: bool,
) -> Result<Option<String>, String> {
    if !confirmed {
        return Err("Review and confirm this action first.".into());
    }
    if !hex(code, 64) {
        return Err("Enter the private code supplied by support.".into());
    }
    let mut url = origin(shown).ok_or("Invalid support address.")?;
    url.set_path("/v1/reports");
    let deleting = report.is_none();
    let req = if let Some(body) = report {
        // Recreate the approved rendering. Refuse hidden, duplicate or unreviewed fields.
        if preview(&body)? != body {
            return Err(INVALID.into());
        }
        client
            .post(url)
            .header("Content-Type", "application/json")
            .body(body)
    } else {
        client.delete(url)
    };
    let mut response = req
        .bearer_auth(code)
        .send()
        .await
        .map_err(|_| UNCONFIRMED)?;
    match response.status() {
        StatusCode::NO_CONTENT if deleting => return Ok(None),
        StatusCode::OK | StatusCode::CREATED if !deleting => {}
        StatusCode::FORBIDDEN => return Err("This support code is invalid or expired.".into()),
        StatusCode::NOT_FOUND if deleting => {
            return Err("No active report found. Check the original code.".into());
        }
        StatusCode::CONFLICT => return Err(
            "That code already has a report. Use it to delete that report or request another code."
                .into(),
        ),
        StatusCode::PAYLOAD_TOO_LARGE | StatusCode::UNPROCESSABLE_ENTITY => {
            return Err(INVALID.into());
        }
        _ => return Err(UNCONFIRMED.into()),
    }
    let mut receipt = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNCONFIRMED)? {
        if receipt.len() + chunk.len() > 512 {
            return Err(UNCONFIRMED.into());
        }
        receipt.extend_from_slice(&chunk);
    }
    let json: Value = serde_json::from_slice(&receipt).map_err(|_| UNCONFIRMED)?;
    let id = json["reference"]
        .as_str()
        .filter(|s| hex(s, 24))
        .ok_or(UNCONFIRMED)?;
    Ok(Some(id.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = include_str!("../../../../support-intake/example.json");

    #[test]
    fn online_report_excludes_written_notes_and_rejects_non_allowlisted_values() {
        let mut report: Value = serde_json::from_str(SAMPLE).unwrap();
        report["user_description"] = "PIN 123456 from /Volumes/Private".into();
        let body = preview(&report.to_string()).unwrap();
        assert_eq!(body, preview(SAMPLE).unwrap());
        assert_eq!(body, preview(&body).unwrap());
        report["session"][0]["operation"] = "/Users/Private".into();
        assert!(preview(&report.to_string()).is_err());
        assert!(preview(&"x".repeat(MAX_BYTES + 1)).is_err());
        for url in [
            "",
            "http://localhost",
            "https://x.example/api",
            "https://name@x.example",
            "https://x.example/?token=one",
        ] {
            assert!(origin(url).is_none());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn private_report_loopback_tls() {
        use std::{
            io::{BufRead, BufReader},
            process::{Child, Command, Stdio},
        };
        struct Fixture(Child);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let mut server = Fixture(
            Command::new("python3")
                .args(["-B", "../../support-intake/test_intake.py", "--fixture"])
                .arg(dir.path())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut ready = String::new();
        BufReader::new(server.0.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        let (port, code) = ready
            .trim()
            .split_once(' ')
            .expect("test TLS service did not start");
        let shown = format!("https://127.0.0.1:{}", port.parse::<u16>().unwrap());
        let cert =
            reqwest::Certificate::from_pem(&std::fs::read(dir.path().join("ca.pem")).unwrap())
                .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let trusted = client().add_root_certificate(cert).build().unwrap();
            let body = preview(SAMPLE).unwrap();
            assert!(
                request(&trusted, &shown, code, Some(body.clone()), false)
                    .await
                    .is_err()
            );
            assert!(
                request(&trusted, &shown, code, Some(format!("{body} ")), true)
                    .await
                    .is_err()
            );
            assert!(
                request(
                    &client().build().unwrap(),
                    &shown,
                    code,
                    Some(body.clone()),
                    true
                )
                .await
                .is_err()
            );
            let receipt = request(&trusted, &shown, code, Some(body.clone()), true)
                .await
                .unwrap()
                .unwrap();
            assert!(hex(&receipt, 24));
            assert_eq!(
                request(&trusted, &shown, code, Some(body), true)
                    .await
                    .unwrap()
                    .as_deref(),
                Some(receipt.as_str())
            );
            assert!(request(&trusted, &shown, code, None, false).await.is_err());
            assert_eq!(
                request(&trusted, &shown, code, None, true).await.unwrap(),
                None
            );
            assert!(request(&trusted, &shown, code, None, true).await.is_err());
        });
    }
}
