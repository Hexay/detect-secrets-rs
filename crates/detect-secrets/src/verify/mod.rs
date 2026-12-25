//! Online verification of secrets, as each plugin's `verify` method does it.

mod http;
mod sigv4;
#[cfg(test)]
mod tests;

use pycompat::json::{Value, loads};
use pyre::{IGNORECASE, Regex};

use crate::baseline::utc_now;
use http::{Request, Send, Unreachable};
use sigv4::Credentials;

const AWS_KEY_ID: &str = "(?:A3T[A-Z0-9]|ABIA|ACCA|AKIA|ASIA)[0-9A-Z]{16}";
const AWS_SECRET: &str = r#"(=|,|\() *([\'"]?)([a-zA-Z0-9\+/=]{40})(\2)(\))?"#;
const CLOUDANT_URL_ACCOUNT: &str = r"(?:https?\:\/\/)(?:[\w\-:%]*\@)?(\w[\w\-]*)\.cloudant\.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    VerifiedFalse = 1,
    Unverified = 2,
    VerifiedTrue = 3,
}

impl From<bool> for Verdict {
    fn from(is_valid: bool) -> Self {
        if is_valid { Verdict::VerifiedTrue } else { Verdict::VerifiedFalse }
    }
}

/// `context` is `None` when upstream has no snippet to offer; plugins that need one are then unverified.
pub fn verify(plugin: &str, secret: &str, context: Option<&[&str]>) -> Verdict {
    let timestamp = || utc_now("", "");
    Verifier { send: &http::send, timestamp: &timestamp }.verify(plugin, secret, context)
}

struct Verifier<'a> {
    send: Send<'a>,
    timestamp: &'a dyn Fn() -> String,
}

impl Verifier<'_> {
    fn verify(&self, plugin: &str, secret: &str, context: Option<&[&str]>) -> Verdict {
        let context = context.unwrap_or_default();
        let result = match plugin {
            "AWSKeyDetector" => self.aws(secret, context),
            "CloudantDetector" => self.cloudant(secret, context),
            "IbmCloudIamDetector" => self.ibm_iam(secret),
            "IbmCosHmacDetector" => self.ibm_cos(secret, context),
            "MailchimpDetector" => self.mailchimp(secret),
            "SlackDetector" => self.slack(secret),
            "SoftlayerDetector" => self.softlayer(secret, context),
            "StripeDetector" => self.stripe(secret),
            "TelegramBotTokenDetector" => {
                self.is_ok(&Request::get(format!("https://api.telegram.org/bot{secret}/getMe"))).map(Verdict::from)
            }
            _ => Ok(Verdict::Unverified),
        };
        result.unwrap_or(Verdict::Unverified)
    }

    fn is_ok(&self, request: &Request) -> Result<bool, Unreachable> {
        Ok((self.send)(request)?.status == 200)
    }

    fn aws(&self, secret: &str, context: &[&str]) -> Result<Verdict, Unreachable> {
        let is_key_id = compile(AWS_KEY_ID, 0).search(secret).is_some_and(|m| m.span(0).is_some_and(|s| s.0 == 0));
        if !is_key_id {
            return Ok(Verdict::Unverified);
        }
        let candidates = find(context, &[compile(AWS_SECRET, 0)], 3);
        for candidate in &candidates {
            let credentials = Credentials { key_id: secret, secret: candidate };
            let request = sigv4::sts_caller_identity(&credentials, &(self.timestamp)());
            if (self.send)(&request)?.status != 403 {
                return Ok(Verdict::VerifiedTrue);
            }
        }
        Ok(if candidates.is_empty() { Verdict::Unverified } else { Verdict::VerifiedFalse })
    }

    fn cloudant(&self, secret: &str, context: &[&str]) -> Result<Verdict, Unreachable> {
        let keyword =
            "(?:hostname|host|username|id|user|userid|user-id|user-name|name|user_id|user_name|uname|account)";
        let assignment = assignment("(?:cloudant|cl|clou)", keyword, r"(\w[\w\-]*)");
        let hosts = find(context, &[assignment, compile(CLOUDANT_URL_ACCOUNT, IGNORECASE)], 1);
        let Some(host) = hosts.first() else { return Ok(Verdict::Unverified) };
        let request = Request::get(format!("https://{host}.cloudant.com/"))
            .header("Content-type", "application/json")
            .basic_auth(&format!("{host}:{secret}"));
        self.is_ok(&request).map(Verdict::from)
    }

    fn ibm_iam(&self, secret: &str) -> Result<Verdict, Unreachable> {
        let fields = [("grant_type", "urn:ibm:params:oauth:grant-type:apikey"), ("apikey", secret)];
        let request = Request::post_form("https://iam.cloud.ibm.com/identity/token", &fields);
        self.is_ok(&request.header("Accept", "application/json")).map(Verdict::from)
    }

    fn ibm_cos(&self, secret: &str, context: &[&str]) -> Result<Verdict, Unreachable> {
        let prefix = "(?:(?:ibm)?[-_]?cos[-_]?(?:hmac)?|)";
        let keyword = "(?:access[-_]?(?:key)?[-_]?(?:id)?|key[-_]?id)";
        let key_ids = find(context, &[assignment(prefix, keyword, "([a-f0-9]{32})")], 1);
        for key_id in &key_ids {
            let request = sigv4::cos_list_buckets(&Credentials { key_id, secret }, &(self.timestamp)());
            if self.is_ok(&request)? {
                return Ok(Verdict::VerifiedTrue);
            }
        }
        Ok(if key_ids.is_empty() { Verdict::Unverified } else { Verdict::VerifiedFalse })
    }

    fn mailchimp(&self, secret: &str) -> Result<Verdict, Unreachable> {
        let Some((_, datacenter)) = secret.split_once("-us") else { return Ok(Verdict::Unverified) };
        let request = Request::get(format!("https://us{datacenter}.api.mailchimp.com/3.0/"));
        self.is_ok(&request.basic_auth(&format!("any_user:{secret}"))).map(Verdict::from)
    }

    fn slack(&self, secret: &str) -> Result<Verdict, Unreachable> {
        if secret.starts_with("https://hooks.slack.com/services/T") {
            let request = Request { method: "POST", body: r#"{"text": ""}"#.into(), ..Request::get(secret) };
            let response = (self.send)(&request.header("Content-Type", "application/json"))?;
            return Ok(["missing_text_or_fallback_or_attachments", "no_text"].contains(&response.body.as_str()).into());
        }
        let response = (self.send)(&Request::post_form("https://slack.com/api/auth.test", &[("token", secret)]))?;
        match loads(&response.body) {
            Ok(Value::Object(body)) => Ok(body.get("ok").is_some_and(Value::is_truthy).into()),
            _ => Err(Unreachable),
        }
    }

    fn softlayer(&self, secret: &str, context: &[&str]) -> Result<Verdict, Unreachable> {
        let keyword = "(?:username|id|user|userid|user-id|user-name|name|user_id|user_name|uname)";
        let regex = assignment("(?:softlayer|sl)(?:_|-|)(?:api|)", keyword, r"(\w(?:\w|_|@|\.|-)+)");
        let usernames = find(context, &[regex], 1);
        let Some(username) = usernames.first() else { return Ok(Verdict::Unverified) };
        let request = Request::get("https://api.softlayer.com/rest/v3/SoftLayer_Account.json")
            .header("Content-type", "application/json")
            .basic_auth(&format!("{username}:{secret}"));
        self.is_ok(&request).map(Verdict::from)
    }

    fn stripe(&self, secret: &str) -> Result<Verdict, Unreachable> {
        let request = Request::get("https://api.stripe.com/v1/charges").basic_auth(&format!("{secret}:"));
        if self.is_ok(&request)? {
            return Ok(Verdict::VerifiedTrue);
        }
        // Restricted keys may be valid and still not see this endpoint.
        Ok(if secret.starts_with("rk_live") { Verdict::Unverified } else { Verdict::VerifiedFalse })
    }
}

fn compile(pattern: &str, flags: u32) -> Regex {
    Regex::new(pattern, flags).expect("built-in regex")
}

/// `RegexBasedDetector.build_assignment_regex`.
fn assignment(prefix: &str, keyword: &str, secret: &str) -> Regex {
    let begin = r#"(?:(?<=\W)|(?<=^))(?:\[|)(?:"|\'|)"#;
    let operator = r#"(?:"|\'|)(?:\]|)(?: *)(?:=|:|:=|=>| +|::)(?: *)(?:"|\'|)"#;
    compile(&format!(r#"{begin}{prefix}(?:_|-|){keyword}{operator}{secret}(?:"|\'|)"#), IGNORECASE)
}

fn find<'l>(context: &[&'l str], regexes: &[Regex], group: usize) -> Vec<&'l str> {
    let matches = |line: &&'l str| {
        let line = *line;
        regexes.iter().flat_map(move |r| r.find_iter(line)).map(move |m| m.text(line, group)).collect::<Vec<_>>()
    };
    context.iter().flat_map(matches).collect()
}
