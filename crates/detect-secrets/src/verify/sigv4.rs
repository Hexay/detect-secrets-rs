//! AWS Signature Version 4, as the AWS and IBM COS verifiers assemble it.

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use super::http::Request;

const ALGORITHM: &str = "AWS4-HMAC-SHA256";
const SIGNED_HEADERS: &str = "host;x-amz-date";

pub struct Credentials<'a> {
    pub key_id: &'a str,
    pub secret: &'a str,
}

/// `timestamp` is UTC, formatted as `%Y%m%dT%H%M%SZ`.
pub fn sts_caller_identity(credentials: &Credentials, timestamp: &str) -> Request {
    let request = Request::post_form(
        "https://sts.amazonaws.com/",
        &[("Action", "GetCallerIdentity"), ("Version", "2011-06-15")],
    );
    let authorization = authorize(credentials, timestamp, "POST", "sts.amazonaws.com", &request.body, "us-east-1/sts");
    request.header("X-Amz-Date", timestamp).header("Authorization", authorization)
}

pub fn cos_list_buckets(credentials: &Credentials, timestamp: &str) -> Request {
    let host = "s3.us.cloud-object-storage.appdomain.cloud";
    let authorization = authorize(credentials, timestamp, "GET", host, "", "us-standard/s3");
    Request::get(format!("https://{host}//")).header("x-amz-date", timestamp).header("Authorization", authorization)
}

/// `target` is `region/service`.
fn authorize(
    credentials: &Credentials,
    timestamp: &str,
    method: &str,
    host: &str,
    body: &str,
    target: &str,
) -> String {
    let path = if method == "GET" { "//" } else { "/" };
    let canonical = format!(
        "{method}\n{path}\n\nhost:{host}\nx-amz-date:{timestamp}\n\n{SIGNED_HEADERS}\n{}",
        hex(&Sha256::digest(body))
    );
    let date = &timestamp[..8];
    let scope = format!("{date}/{target}/aws4_request");
    let to_sign = format!("{ALGORITHM}\n{timestamp}\n{scope}\n{}", hex(&Sha256::digest(canonical)));

    let initial = format!("AWS4{}", credentials.secret).into_bytes();
    let key = scope.split('/').fold(initial, |key, part| sign(&key, part));
    format!(
        "{ALGORITHM} Credential={}/{scope}, SignedHeaders={SIGNED_HEADERS}, Signature={}",
        credentials.key_id,
        hex(&sign(&key, &to_sign))
    )
}

fn sign(key: &[u8], message: &str) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(message.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
