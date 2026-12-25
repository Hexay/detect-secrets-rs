//! `plugins.keyword`: values assigned to secret-sounding names.

use pycompat::json::Value;
use pyre::{IGNORECASE, Regex};

use crate::crash::{Result, Stop, crash};
use crate::filetype::FileType;

const DENYLIST: &str = "api_?key|auth_?key|service_?key|account_?key|db_?key|database_?key|priv_?key|private_?key|\
                        client_?key|db_?pass|database_?pass|key_?pass|password|passwd|pwd|secret|contraseña|contrasena";
const CLOSING: &str = r#"[]\'"]{0,2}"#;
const QUOTE: &str = r#"[\'"`]"#;
const SECRET: &str = r#"(?=[^\v\'\"]*)(?=\w+)[^\v\'\"]*[^\v,\'\"`]"#;

/// A regex and the group that holds the secret.
struct Rule(Regex, usize);

pub struct Keyword {
    exclude: Option<Regex>,
    config: Vec<Rule>,
    golang: Vec<Rule>,
    common_c: Vec<Rule>,
    c_plus_plus: Vec<Rule>,
    quotes_required: Vec<Rule>,
}

impl Keyword {
    pub fn new(exclude: Option<&Value>) -> Result<Self> {
        let exclude = match exclude {
            None | Some(Value::Null) => None,
            Some(Value::Str(s)) if s.is_empty() => None,
            Some(Value::Str(s)) => {
                Some(Regex::new(s, IGNORECASE).map_err(|e| Stop::Crash(format!("re.PatternError: {e}")))?)
            }
            Some(_) => return crash("TypeError: first argument must be string or compiled pattern"),
        };

        let name = format!(r"({DENYLIST})\w*");
        let ignore_case = |pattern: String, group| Rule(compile(&pattern, IGNORECASE), group);
        let colon_equal = || ignore_case(format!(r"{name}({CLOSING})?\s*:=\s*({QUOTE}?)({SECRET})(\3)"), 4);
        let colon = || ignore_case(format!(r"{name}({CLOSING})?:\s*({QUOTE}?)({SECRET})(\3)"), 4);
        let colon_quoted = || ignore_case(format!(r"{name}({CLOSING})?:(\s*)({QUOTE})({SECRET})(\4)"), 5);
        let c_assign = || ignore_case(format!(r#"{name}((\[[0-9]*\]))?\s*[!=]{{1,2}}\s*(@)?(")({SECRET})(\5)"#), 6);
        let c_call = || Rule(compile(&format!(r#"{name}(.assign)?\((")({SECRET})(\3)"#), 0), 4);
        let equal = || ignore_case(format!(r"{name}({CLOSING})?\s*(={{1,3}}|!==?)\s*({QUOTE}?)({SECRET})(\4)"), 5);
        let equal_quoted =
            || ignore_case(format!(r"{name}({CLOSING})?\s*(={{1,3}}|!==?)\s*({QUOTE})({SECRET})(\4)"), 5);
        let reversed = || Rule(compile(&format!(r"({QUOTE})({SECRET})(\1)\s*[!=]{{2,3}}\s*\w*{name}"), 0), 2);
        let semicolon = || ignore_case(format!(r"{name}[^\s]{{0,50}}?\s*({QUOTE})({SECRET})(\2);"), 3);
        let arrow = || ignore_case(format!(r"{name}({CLOSING})?\s*=>?\s*({QUOTE})({SECRET})(\3)"), 4);

        Ok(Keyword {
            exclude,
            config: vec![colon(), reversed(), equal(), semicolon()],
            golang: vec![colon_equal(), reversed(), equal(), semicolon()],
            common_c: vec![c_assign()],
            c_plus_plus: vec![c_call(), equal_quoted()],
            quotes_required: vec![colon_quoted(), reversed(), equal_quoted(), semicolon(), arrow()],
        })
    }

    pub fn exclude_pattern(&self) -> &str {
        self.exclude.as_ref().map_or("", Regex::pattern)
    }

    pub fn analyze<'l>(&self, filetype: FileType, line: &'l str, out: &mut Vec<&'l str>) {
        let rules = match filetype {
            FileType::Yaml | FileType::Config => &self.config,
            FileType::Go => &self.golang,
            FileType::CommonC => &self.common_c,
            FileType::CPlusPlus => &self.c_plus_plus,
            _ => &self.quotes_required,
        };
        if self.exclude.as_ref().is_some_and(|e| e.is_match(line)) {
            return;
        }
        out.extend(rules.iter().filter_map(|Rule(regex, group)| Some(regex.search(line)?.text(line, *group))));
    }
}

fn compile(pattern: &str, flags: u32) -> Regex {
    Regex::new(pattern, flags).expect("built-in regex")
}

#[cfg(test)]
mod tests {
    use pycompat::json::{Value, loads};

    use super::*;

    /// `testdata/keyword_patterns.json` lists `[pattern, flags, group]` as detect-secrets 1.5.0 compiles them.
    #[test]
    fn patterns_match_upstream() {
        let keyword = Keyword::new(None).unwrap();
        let sets = [&keyword.config, &keyword.golang, &keyword.common_c, &keyword.c_plus_plus, &keyword.quotes_required];
        let ours = sets.into_iter().flatten().map(|Rule(regex, group)| (regex.pattern().to_owned(), *group as i64));

        let Ok(Value::Array(expected)) = loads(include_str!("../../testdata/keyword_patterns.json")) else {
            panic!("invalid test data")
        };
        let theirs = expected.iter().map(|entry| match entry {
            Value::Array(fields) => match &fields[..] {
                [Value::Str(pattern), Value::Int(_), Value::Int(group)] => (pattern.clone(), *group),
                _ => panic!("invalid entry"),
            },
            _ => panic!("invalid entry"),
        });
        assert_eq!(ours.collect::<Vec<_>>(), theirs.collect::<Vec<_>>());
    }
}
