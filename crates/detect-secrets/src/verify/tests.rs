//! Expected requests come from `tools/verify_vectors.py`. All keys are synthetic and nothing is sent.

use std::cell::RefCell;

use super::http::{Request, Response, Unreachable};
use super::{Verdict, Verifier};

fn run(plugin: &str, secret: &str, context: &[&str], status: u16, body: &str) -> (Verdict, Vec<Request>) {
    let sent = RefCell::new(Vec::new());
    let send = |request: &Request| {
        sent.borrow_mut().push(request.clone());
        if status == 0 { Err(Unreachable) } else { Ok(Response { status, body: body.into() }) }
    };
    let timestamp = || "20240203T040506Z".to_owned();
    let verdict = Verifier { send: &send, timestamp: &timestamp }.verify(plugin, secret, Some(context));
    (verdict, sent.into_inner())
}

/// Method, URL, body and the header that carries the credentials.
fn request(plugin: &str, secret: &str, context: &[&str]) -> (String, String) {
    let (verdict, sent) = run(plugin, secret, context, 200, r#"{"ok": true}"#);
    assert_eq!(verdict, Verdict::VerifiedTrue);
    let auth = sent[0].headers.iter().find(|(name, _)| *name == "Authorization");
    let summary = format!("{} {} {}", sent[0].method, sent[0].url, sent[0].body);
    (summary, auth.map(|(_, value)| value.clone()).unwrap_or_default())
}

#[test]
fn signed_requests_match_upstream() {
    let line = format!("x = '{}'", "a".repeat(40));
    let (summary, auth) = request("AWSKeyDetector", &format!("AKIA{}", "Z".repeat(16)), &[&line]);
    assert_eq!(summary, "POST https://sts.amazonaws.com/ Action=GetCallerIdentity&Version=2011-06-15");
    assert_eq!(
        auth,
        "AWS4-HMAC-SHA256 Credential=AKIAZZZZZZZZZZZZZZZZ/20240203/us-east-1/sts/aws4_request, \
         SignedHeaders=host;x-amz-date, \
         Signature=8c43de0a36be8de70d840afef254328c2c86af44a736dac0af6384591549e693"
    );

    let line = format!("access_key_id = {}", "e".repeat(32));
    let (summary, auth) = request("IbmCosHmacDetector", &"d".repeat(48), &[&line]);
    assert_eq!(summary, "GET https://s3.us.cloud-object-storage.appdomain.cloud// ");
    assert!(auth.ends_with("Signature=6a6eb74e827c54561d919da063eecbf3a9be73b0e8b8ca4e596f479cf215c141"), "{auth}");
}

#[test]
fn basic_auth_requests_match_upstream() {
    let (summary, auth) = request("CloudantDetector", &"b".repeat(24), &["cloudant_user = acct-1"]);
    assert_eq!(summary, "GET https://acct-1.cloudant.com/ ");
    assert_eq!(auth, "Basic YWNjdC0xOmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYg==");

    let (summary, auth) = request("MailchimpDetector", &format!("{}-us12", "f".repeat(32)), &[]);
    assert_eq!(summary, "GET https://us12.api.mailchimp.com/3.0/ ");
    assert_eq!(auth, "Basic YW55X3VzZXI6ZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmYtdXMxMg==");

    let (_, auth) = request("StripeDetector", &format!("rk_live_{}", "h".repeat(24)), &[]);
    assert_eq!(auth, "Basic cmtfbGl2ZV9oaGhoaGhoaGhoaGhoaGhoaGhoaGhoaGg6");

    let (_, auth) = request("SoftlayerDetector", &"g".repeat(64), &["sl_user = me@x.com"]);
    assert!(auth.starts_with("Basic bWVAeC5jb206Z2dn"), "{auth}");
}

#[test]
fn form_requests_match_upstream() {
    let (summary, _) = request("IbmCloudIamDetector", "c", &[]);
    assert_eq!(
        summary,
        "POST https://iam.cloud.ibm.com/identity/token \
         grant_type=urn%3Aibm%3Aparams%3Aoauth%3Agrant-type%3Aapikey&apikey=c"
    );
    assert_eq!(request("SlackDetector", "xoxb-1-a", &[]).0, "POST https://slack.com/api/auth.test token=xoxb-1-a");
}

#[test]
fn verdicts() {
    let restricted = format!("rk_live_{}", "h".repeat(24));
    let standard = format!("sk_live_{}", "h".repeat(24));
    assert_eq!(run("StripeDetector", &restricted, &[], 401, "").0, Verdict::Unverified);
    assert_eq!(run("StripeDetector", &standard, &[], 401, "").0, Verdict::VerifiedFalse);
    assert_eq!(run("StripeDetector", &standard, &[], 0, "").0, Verdict::Unverified);
    assert_eq!(run("SlackDetector", "xoxb-1-a", &[], 200, r#"{"ok": false}"#).0, Verdict::VerifiedFalse);
    let webhook = ["https://hooks.slack.com", "services/Tx/By/z"].join("/");
    assert_eq!(run("SlackDetector", &webhook, &[], 400, "no_text").0, Verdict::VerifiedTrue);

    let (verdict, sent) = run("CloudantDetector", "b", &["nothing here"], 200, "");
    assert_eq!((verdict, sent.len()), (Verdict::Unverified, 0));
    assert_eq!(run("GitHubTokenDetector", "x", &[], 200, "").0, Verdict::Unverified);
}
