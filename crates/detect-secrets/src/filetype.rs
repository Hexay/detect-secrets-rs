//! `util.filetype`: file extension to language family.

use pycompat::path::extension;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileType {
    /// Keyword regexes that require quotes around the value.
    QuotesRequired,
    /// Known to upstream but without keyword regexes of its own, so it uses the quoted ones.
    KnownWithoutKeywords,
    Go,
    CommonC,
    CPlusPlus,
    Yaml,
    Config,
    Other,
}

pub fn of(filename: &str) -> FileType {
    match extension(filename) {
        ".cls" | ".java" | ".js" | ".py" | ".pyi" | ".swift" | ".tf" => FileType::QuotesRequired,
        ".example" | ".php" => FileType::KnownWithoutKeywords,
        ".go" => FileType::Go,
        ".m" | ".cs" | ".c" => FileType::CommonC,
        ".cpp" => FileType::CPlusPlus,
        ".eyaml" | ".yaml" | ".yml" => FileType::Yaml,
        ".cnf" | ".conf" | ".cfg" | ".cf" | ".ini" | ".properties" | ".toml" => FileType::Config,
        _ => FileType::Other,
    }
}
