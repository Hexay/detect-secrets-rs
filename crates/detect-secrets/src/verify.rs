//! Online verification of secrets, as each plugin's `verify` method does it.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    VerifiedFalse = 1,
    Unverified = 2,
    VerifiedTrue = 3,
}

/// `context` is `None` when upstream has no snippet to offer; plugins that need one are then unverified.
pub fn verify(_plugin: &str, _secret: &str, _context: Option<&[&str]>) -> Verdict {
    Verdict::Unverified
}
