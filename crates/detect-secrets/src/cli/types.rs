//! `type=` callables of the command-line options.

use pyargparse::{ConvertError, Value, num, url};

pub const PLUGIN_NAMES: [&str; 27] = [
    "ArtifactoryDetector",
    "AWSKeyDetector",
    "AzureStorageKeyDetector",
    "BasicAuthDetector",
    "CloudantDetector",
    "DiscordBotTokenDetector",
    "GitHubTokenDetector",
    "GitLabTokenDetector",
    "Base64HighEntropyString",
    "HexHighEntropyString",
    "IbmCloudIamDetector",
    "IbmCosHmacDetector",
    "IPPublicDetector",
    "JwtTokenDetector",
    "KeywordDetector",
    "MailchimpDetector",
    "NpmDetector",
    "OpenAIDetector",
    "PrivateKeyDetector",
    "PypiTokenDetector",
    "SendGridDetector",
    "SlackDetector",
    "SoftlayerDetector",
    "SquareOAuthDetector",
    "StripeDetector",
    "TelegramBotTokenDetector",
    "TwilioKeyDetector",
];

pub type Converted = Result<Value, ConvertError>;

fn accept(text: impl Into<String>) -> Converted {
    Ok(Value::Str(text.into()))
}

fn reject(message: String) -> Converted {
    Err(ConvertError::Message(message))
}

fn is_file(path: &str) -> bool {
    std::path::Path::new(path).is_file()
}

pub fn valid_path(path: &str) -> Converted {
    if is_file(path) { accept(path) } else { reject(format!("Invalid path: {path}")) }
}

pub fn valid_plugin_file(path: &str) -> Converted {
    if is_file(path) { accept(path) } else { reject(format!("{path} is not a valid file.")) }
}

pub fn valid_plugin_name(name: &str) -> Converted {
    if PLUGIN_NAMES.contains(&name) { accept(name) } else { reject(format!("Invalid plugin classname: {name}")) }
}

pub fn entropy_limit(text: &str) -> Converted {
    let value = num::parse_float(text).ok_or(ConvertError::Invalid)?;
    if !(0.0..=8.0).contains(&value) && !value.is_nan() {
        return reject(format!("{text} must be between 0.0 and 8.0"));
    }
    Ok(Value::Float(value))
}

pub fn int(text: &str) -> Converted {
    num::parse_int(text).map(Value::Int).ok_or(ConvertError::Invalid)
}

pub fn float(text: &str) -> Converted {
    num::parse_float(text).map(Value::Float).ok_or(ConvertError::Invalid)
}

/// Accepts `python.module.path`, `file.py::function` and `file://file.py::function`.
pub fn valid_filter_path(path: &str) -> Converted {
    let mut path = path.to_owned();
    let mut parts = url::parse(&path).ok_or(ConvertError::Invalid)?;
    if parts.scheme.is_empty() && path.contains("::") {
        path.insert_str(0, "file://");
        parts = url::parse(&path).ok_or(ConvertError::Invalid)?;
    }
    if parts.scheme == "file" {
        if parts.path.split("::").count() != 2 {
            return reject("Did not specify function name for imported file.".into());
        }
        // Drops seven characters whatever they are, as upstream does for `file:x::y`.
        let rest = path.char_indices().nth("file://".len()).map_or("", |(i, _)| &path[i..]);
        let file = rest.split("::").next().unwrap_or("");
        if !is_file(file) {
            return reject(format!("{file} is not a valid file."));
        }
    } else if !parts.scheme.is_empty() {
        return reject(format!("{path} is not a valid filter path."));
    }
    accept(path)
}
