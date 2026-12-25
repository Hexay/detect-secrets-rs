//! Built-in detectors. Regexes are the ones detect-secrets 1.5.0 compiles, in discovery order.

use pyre::{IGNORECASE, VERBOSE};

use super::{Spec, SpecKind};

#[rustfmt::skip]
pub const BUILTIN: &[Spec] = &[
    Spec {
        name: "ArtifactoryDetector",
        secret_type: "Artifactory Credentials",
        kind: SpecKind::Regex(&[
            (r#"(?:\s|=|:|"|^)AKC[a-zA-Z0-9]{10,}(?:\s|"|$)"#, 0),
            (r#"(?:\s|=|:|"|^)AP[\dABCDEF][a-zA-Z0-9]{8,}(?:\s|"|$)"#, 0),
        ]),
    },
    Spec {
        name: "AWSKeyDetector",
        secret_type: "AWS Access Key",
        kind: SpecKind::Regex(&[
            (r"(?:A3T[A-Z0-9]|ABIA|ACCA|AKIA|ASIA)[0-9A-Z]{16}", 0),
            (r#"aws.{0,20}?(?:key|pwd|pw|password|pass|token).{0,20}?[\'\"]([0-9a-zA-Z/+]{40})[\'\"]"#, IGNORECASE),
        ]),
    },
    Spec {
        name: "AzureStorageKeyDetector",
        secret_type: "Azure Storage Account access key",
        kind: SpecKind::Regex(&[
            (r"AccountKey=[a-zA-Z0-9+\/=]{88}", 0),
        ]),
    },
    Spec {
        name: "BasicAuthDetector",
        secret_type: "Basic Auth Credentials",
        kind: SpecKind::Regex(&[
            (r"://[^:/\?\#\[\]@!\$\&'\(\)\*\+,;=\s]+:([^:/\?\#\[\]@!\$\&'\(\)\*\+,;=\s]+)@", 0),
        ]),
    },
    Spec {
        name: "CloudantDetector",
        secret_type: "Cloudant Credentials",
        kind: SpecKind::Regex(&[
            (r#"(?:(?<=\W)|(?<=^))(?:\[|)(?:"|\'|)(?:cloudant|cl|clou)(?:_|-|)(?:api|)(?:key|pwd|pw|password|pass|token)(?:"|\'|)(?:\]|)(?: *)(?:=|:|:=|=>| +|::)(?: *)(?:"|\'|)([0-9a-f]{64})(?:"|\'|)"#, IGNORECASE),
            (r#"(?:(?<=\W)|(?<=^))(?:\[|)(?:"|\'|)(?:cloudant|cl|clou)(?:_|-|)(?:api|)(?:key|pwd|pw|password|pass|token)(?:"|\'|)(?:\]|)(?: *)(?:=|:|:=|=>| +|::)(?: *)(?:"|\'|)([a-z]{24})(?:"|\'|)"#, IGNORECASE),
            (r"(?:https?\:\/\/)[\w\-]+\:([0-9a-f]{64})\@[\w\-]+\.cloudant\.com", IGNORECASE),
            (r"(?:https?\:\/\/)[\w\-]+\:([a-z]{24})\@[\w\-]+\.cloudant\.com", IGNORECASE),
        ]),
    },
    Spec {
        name: "DiscordBotTokenDetector",
        secret_type: "Discord Bot Token",
        kind: SpecKind::Regex(&[
            (r"[MNO][a-zA-Z\d_-]{23,25}\.[a-zA-Z\d_-]{6}\.[a-zA-Z\d_-]{27}", 0),
        ]),
    },
    Spec {
        name: "GitHubTokenDetector",
        secret_type: "GitHub Token",
        kind: SpecKind::Regex(&[
            (r"(ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9_]{36}", 0),
        ]),
    },
    Spec {
        name: "GitLabTokenDetector",
        secret_type: "GitLab Token",
        kind: SpecKind::Regex(&[
            (r"(glpat|gldt|glft|glsoat|glrt)-[A-Za-z0-9_\-]{20,50}(?!\w)", 0),
            (r"GR1348941[A-Za-z0-9_\-]{20,50}(?!\w)", 0),
            (r"glcbt-([0-9a-fA-F]{2}_)?[A-Za-z0-9_\-]{20,50}(?!\w)", 0),
            (r"glimt-[A-Za-z0-9_\-]{25}(?!\w)", 0),
            (r"glptt-[A-Za-z0-9_\-]{40}(?!\w)", 0),
            (r"glagent-[A-Za-z0-9_\-]{50,1024}(?!\w)", 0),
            (r"gloas-[A-Za-z0-9_\-]{64}(?!\w)", 0),
        ]),
    },
    Spec {
        name: "Base64HighEntropyString",
        secret_type: "Base64 High Entropy String",
        kind: SpecKind::Base64,
    },
    Spec {
        name: "HexHighEntropyString",
        secret_type: "Hex High Entropy String",
        kind: SpecKind::Hex,
    },
    Spec {
        name: "IbmCloudIamDetector",
        secret_type: "IBM Cloud IAM Key",
        kind: SpecKind::Regex(&[
            (r#"(?:(?<=\W)|(?<=^))(?:\[|)(?:"|\'|)(?:ibm(?:_|-|)cloud(?:_|-|)iam|cloud(?:_|-|)iam|ibm(?:_|-|)cloud|ibm(?:_|-|)iam|ibm|iam|cloud|)(?:_|-|)(?:api|)(?:_|-|)(?:key|pwd|password|pass|token)(?:"|\'|)(?:\]|)(?: *)(?:=|:|:=|=>| +|::)(?: *)(?:"|\'|)([a-zA-Z0-9_\-]{44}(?![a-zA-Z0-9_\-]))(?:"|\'|)"#, IGNORECASE),
        ]),
    },
    Spec {
        name: "IbmCosHmacDetector",
        secret_type: "IBM COS HMAC Credentials",
        kind: SpecKind::Regex(&[
            (r#"(?:(?<=\W)|(?<=^))(?:\[|)(?:"|\'|)(?:(?:ibm)?[-_]?cos[-_]?(?:hmac)?|)(?:_|-|)(?:secret[-_]?(?:access)?[-_]?key)(?:"|\'|)(?:\]|)(?: *)(?:=|:|:=|=>| +|::)(?: *)(?:"|\'|)([a-f0-9]{48}(?![a-f0-9]))(?:"|\'|)"#, IGNORECASE),
        ]),
    },
    Spec {
        name: "IPPublicDetector",
        secret_type: "Public IP (ipv4)",
        kind: SpecKind::Regex(&[
            (r#"
        (?<![\w.])         # Negative lookbehind: Ensures no preceding word character or dot
        (                  # Start of the main capturing group
            (?!            # Negative lookahead: Ensures the following pattern doesn't match
                192\.168\. # Exclude "192.168."
                |127\.     # Exclude "127."
                |10\.      # Exclude "10."
                |172\.(?:1[6-9]|2[0-9]|3[01])   # Exclude "172." with specific ranges
            )
            (?:            # Non-capturing group for octets
                           # Match numbers 0-255 followed by dot, properly handle leading zeros
                (?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9][0-9]|[0-9])\.
            ){3}           # Repeat for three octets
                           # Match final octet (0-255), properly handle leading zeros
            (?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9][0-9]|[0-9])
            (?:            # Optional non-capturing group for port number
                :\d{1,5}   # Match colon followed by 1 to 5 digits
            )?
        )                  # End of the main capturing group
        (?![\w.])          # Negative lookahead: Ensures no following word character or dot
    "#, IGNORECASE | VERBOSE),
        ]),
    },
    Spec {
        name: "JwtTokenDetector",
        secret_type: "JSON Web Token",
        kind: SpecKind::Jwt,
    },
    Spec {
        name: "KeywordDetector",
        secret_type: "Secret Keyword",
        kind: SpecKind::Keyword,
    },
    Spec {
        name: "MailchimpDetector",
        secret_type: "Mailchimp Access Key",
        kind: SpecKind::Regex(&[
            (r"[0-9a-z]{32}-us[0-9]{1,2}", 0),
        ]),
    },
    Spec {
        name: "NpmDetector",
        secret_type: "NPM tokens",
        kind: SpecKind::Regex(&[
            (r"\/\/.+\/:_authToken=\s*((npm_.+)|([A-Fa-f0-9-]{36})).*", 0),
        ]),
    },
    Spec {
        name: "OpenAIDetector",
        secret_type: "OpenAI Token",
        kind: SpecKind::Regex(&[
            (r"sk-[A-Za-z0-9-_]*[A-Za-z0-9]{20}T3BlbkFJ[A-Za-z0-9]{20}", 0),
        ]),
    },
    Spec {
        name: "PrivateKeyDetector",
        secret_type: "Private Key",
        kind: SpecKind::Regex(&[
            (r"BEGIN DSA PRIVATE KEY", 0),
            (r"BEGIN EC PRIVATE KEY", 0),
            (r"BEGIN OPENSSH PRIVATE KEY", 0),
            (r"BEGIN PGP PRIVATE KEY BLOCK", 0),
            (r"BEGIN PRIVATE KEY", 0),
            (r"BEGIN RSA PRIVATE KEY", 0),
            (r"BEGIN SSH2 ENCRYPTED PRIVATE KEY", 0),
            (r"PuTTY-User-Key-File-2", 0),
        ]),
    },
    Spec {
        name: "PypiTokenDetector",
        secret_type: "PyPI Token",
        kind: SpecKind::Regex(&[
            (r"pypi-AgEIcHlwaS5vcmc[A-Za-z0-9-_]{70,}", 0),
            (r"pypi-AgENdGVzdC5weXBpLm9yZw[A-Za-z0-9-_]{70,}", 0),
        ]),
    },
    Spec {
        name: "SendGridDetector",
        secret_type: "SendGrid API Key",
        kind: SpecKind::Regex(&[
            (r"SG\.[a-zA-Z0-9_-]{22}\.[a-zA-Z0-9_-]{43}", 0),
        ]),
    },
    Spec {
        name: "SlackDetector",
        secret_type: "Slack Token",
        kind: SpecKind::Regex(&[
            (r"xox(?:a|b|p|o|s|r)-(?:\d+-)+[a-z0-9]+", IGNORECASE),
            (r"https://hooks\.slack\.com/services/T[a-zA-Z0-9_]+/B[a-zA-Z0-9_]+/[a-zA-Z0-9_]+", IGNORECASE | VERBOSE),
        ]),
    },
    Spec {
        name: "SoftlayerDetector",
        secret_type: "SoftLayer Credentials",
        kind: SpecKind::Regex(&[
            (r#"(?:(?<=\W)|(?<=^))(?:\[|)(?:"|\'|)(?:softlayer|sl)(?:_|-|)(?:api|)(?:_|-|)(?:key|pwd|password|pass|token)(?:"|\'|)(?:\]|)(?: *)(?:=|:|:=|=>| +|::)(?: *)(?:"|\'|)([a-z0-9]{64})(?:"|\'|)"#, IGNORECASE),
            (r"(?:http|https)://api.softlayer.com/soap/(?:v3|v3.1)/([a-z0-9]{64})", IGNORECASE),
        ]),
    },
    Spec {
        name: "SquareOAuthDetector",
        secret_type: "Square OAuth Secret",
        kind: SpecKind::Regex(&[
            (r"sq0csp-[0-9A-Za-z\\\-_]{43}", 0),
        ]),
    },
    Spec {
        name: "StripeDetector",
        secret_type: "Stripe Access Key",
        kind: SpecKind::Regex(&[
            (r"(?:r|s)k_live_[0-9a-zA-Z]{24}", 0),
        ]),
    },
    Spec {
        name: "TelegramBotTokenDetector",
        secret_type: "Telegram Bot Token",
        kind: SpecKind::Regex(&[
            (r"\d{8,10}:[0-9A-Za-z_-]{35}", 0),
        ]),
    },
    Spec {
        name: "TwilioKeyDetector",
        secret_type: "Twilio API Key",
        kind: SpecKind::Regex(&[
            (r"AC[a-z0-9]{32}", 0),
            (r"SK[a-z0-9]{32}", 0),
        ]),
    },
];
