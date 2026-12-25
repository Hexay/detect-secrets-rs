//! Definitions of the `detect-secrets` and `detect-secrets-hook` parsers (`core/usage/*.py`).

use super::types::{entropy_limit, float, int, valid_filter_path, valid_path, valid_plugin_file, valid_plugin_name};
use pyargparse::{Arg, Parser, Value};

pub const VERSION: &str = "1.5.0";

/// Optional Python packages upstream probes for; each adds command-line options.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Extras {
    pub word_list: bool,
    pub gibberish: bool,
}

fn base_parser(prog: &str) -> Parser {
    let mut p = Parser::new(prog, None);
    p.add(Arg::option(&["-v", "--verbose"], "verbose").count().help("Verbose mode."));
    p.add(Arg::option(&["--version"], "version").version(VERSION).help("Display version information."));
    p.add(
        Arg::option(&["-C"], "custom_root")
            .exactly(1)
            .metavar("<path>")
            .help("Run as if detect-secrets was started in <path>, rather than in the current working directory."),
    );
    p.add(Arg::option(&["-c", "--cores"], "num_cores").exactly(1).convert("int", int).help(
        "Specify the number of cores to use for parallel processing. Defaults to \
         using the max cores on the current host.",
    ));
    p
}

fn baseline_option(help: &'static str) -> Arg {
    Arg::option(&["--baseline"], "baseline").exactly(1).metavar("FILENAME").convert("valid_path", valid_path).help(help)
}

fn add_plugin_options(p: &mut Parser) {
    let group = p.group(
        "plugin options",
        Some(
            "Configure settings for each secret scanning ruleset. By default, all plugins are enabled \
             unless explicitly disabled.",
        ),
    );
    let options = [
        Arg::option(&["--list-all-plugins"], "list_all_plugins")
            .store_true()
            .help("Lists all plugins that will be used for the scan."),
        Arg::option(&["-p", "--plugin"], "plugin")
            .append()
            .exactly(1)
            .convert("valid_looking_paths", valid_plugin_file)
            .help("Specify path to custom secret detector plugin."),
        Arg::option(&["--base64-limit"], "base64_limit")
            .optional(Value::None)
            .convert("minmax_type", entropy_limit)
            .help(
                "Sets the entropy limit for high entropy strings. Value must be between 0.0 and 8.0, \
                 defaults to 4.5.",
            ),
        Arg::option(&["--hex-limit"], "hex_limit").optional(Value::None).convert("minmax_type", entropy_limit).help(
            "Sets the entropy limit for high entropy strings. Value must be between 0.0 and 8.0, defaults to 3.0.",
        ),
        Arg::option(&["--disable-plugin"], "disable_plugin")
            .append()
            .exactly(1)
            .convert("valid_plugin_name", valid_plugin_name)
            .help("Plugin class names to disable. e.g. Base64HighEntropyString"),
    ];
    for option in options {
        p.add_to(group, option);
    }
}

fn add_filter_options(p: &mut Parser, extras: Extras) {
    let group = p.group(
        "filter options",
        Some("Configure settings for filtering out secrets after they are flagged by the engine."),
    );
    let verify = p.mutex();
    let no_verify = Arg::option(&["-n", "--no-verify"], "no_verify").store_true();
    p.add_exclusive(group, verify, no_verify.help("Disables additional verification of secrets via network call."));
    let only_verified = Arg::option(&["--only-verified"], "only_verified").store_true();
    p.add_exclusive(group, verify, only_verified.help("Only flags secrets that can be verified."));

    let mut options = vec![
        Arg::option(&["--exclude-lines"], "exclude_lines")
            .append()
            .help("If lines match this regex, it will be ignored."),
        Arg::option(&["--exclude-files"], "exclude_files")
            .append()
            .help("If filenames match this regex, it will be ignored."),
        Arg::option(&["--exclude-secrets"], "exclude_secrets")
            .append()
            .help("If secrets match this regex, it will be ignored."),
    ];
    if extras.word_list {
        options.push(
            Arg::option(&["--word-list"], "word_list_file")
                .convert("valid_path", valid_path)
                .help("Text file with a list of words, if a secret contains a word in the list we ignore it."),
        );
    }
    if extras.gibberish {
        options.push(
            Arg::option(&["--gibberish-model"], "gibberish_model_file")
                .convert("valid_path", valid_path)
                .help("Path to model trained with gibberish-detector."),
        );
        options.push(
            Arg::option(&["--gibberish-limit"], "gibberish_limit")
                .convert("float", float)
                .help("Threshold to determine whether a string is gibberish."),
        );
    }
    options.push(
        Arg::option(&["-f", "--filter"], "filter")
            .append()
            .exactly(1)
            .convert("valid_looking_paths", valid_filter_path)
            .help(
                "Specify path to custom filter. May be a python module path \
                 (e.g. detect_secrets.filters.common.is_invalid_file) or a local file path \
                 (e.g. file://path/to/file.py::function_name).",
            ),
    );
    options.push(
        Arg::option(&["--disable-filter"], "disable_filter")
            .append()
            .exactly(1)
            .help("Specify filter to disable. e.g. detect_secrets.filters.common.is_invalid_file"),
    );
    for option in options {
        p.add_to(group, option);
    }
}

fn scan_parser(prog: String, extras: Extras) -> Parser {
    let mut p = Parser::new(
        prog,
        Some(
            "Scans a repository for secrets in code. The generated output is compatible with \
             `detect-secrets-hook --baseline`.",
        ),
    );
    p.add(
        Arg::option(&["--string"], "string")
            .optional(Value::Bool(true))
            .help("Scans an individual string, and displays configured plugins' verdict."),
    );
    p.add(Arg::option(&["--only-allowlisted"], "only_allowlisted").store_true().help(
        "Only scans the lines that are flagged with `allowlist secret`. This helps verify that \
         individual exceptions are indeed non-secrets.",
    ));
    p.add(
        Arg::positional("path")
            .zero_or_more()
            .default(Value::List(vec![Value::Str(".".into())]))
            .help("Scans the entire codebase and outputs a snapshot of currently identified secrets."),
    );
    let group = p.group("scan options", None);
    let options = [
        Arg::option(&["--all-files"], "all_files")
            .store_true()
            .help("Scan all files recursively (as compared to only scanning git tracked files)."),
        baseline_option("If provided, will update existing baseline by importing settings from it."),
        Arg::option(&["--force-use-all-plugins"], "force_use_all_plugins").store_true().help(
            "If a baseline is provided, detect-secrets will default to loading the plugins specified by \
             that baseline. However, this may also mean it doesn't perform the scan with the latest \
             plugins. If this flag is provided, it will always use the latest plugins",
        ),
        Arg::option(&["--slim"], "slim").store_true().help(
            "Slim baselines are created with the intention of minimizing differences between commits. \
             However, they are not compatible with the `audit` functionality, and slim baselines will \
             need to be remade to be audited.",
        ),
    ];
    for option in options {
        p.add_to(group, option);
    }
    add_plugin_options(&mut p);
    add_filter_options(&mut p, extras);
    p
}

fn audit_parser(prog: String) -> Parser {
    let mut p = Parser::new(
        prog,
        Some(
            "Auditing a baseline allows analysts to label results, and optimize plugins for \
             the highest signal-to-noise ratio for their environment.",
        ),
    );
    p.add(
        Arg::positional("filename")
            .one_or_more()
            .help("Audit a given baseline file to distinguish the difference between false and true positives."),
    );
    p.add(Arg::option(&["--diff"], "diff").store_true().help(
        "Allows the comparison of two baseline files, in order to effectively distinguish the \
         difference between various plugin configurations.",
    ));
    p.add(
        Arg::option(&["--stats"], "stats")
            .store_true()
            .help("Displays the results of an interactive auditing session which have been saved to a baseline file."),
    );
    p.add(Arg::option(&["--report"], "report").store_true().help("Displays a report with the secrets detected"));
    let reporting = p.group(
        "reporting",
        Some(
            "Display a report with all the findings and the made decisions. \
             To be used with the report mode (--report).",
        ),
    );
    let only = p.mutex();
    let real = Arg::option(&["--only-real"], "only_real").store_true();
    p.add_exclusive(reporting, only, real.help("Only includes real secrets in the report"));
    let fake = Arg::option(&["--only-false"], "only_false").store_true();
    p.add_exclusive(reporting, only, fake.help("Only includes false positives in the report"));
    let analytics = p.group(
        "analytics",
        Some(
            "Quantify the success of your plugins based on the labelled results in your baseline. \
             To be used with the statistics mode (--stats).",
        ),
    );
    p.add_to(
        analytics,
        Arg::option(&["--json"], "json").store_true().help("Outputs results in a machine-readable format."),
    );
    p
}

pub fn console_parser(prog: &str, extras: Extras) -> Parser {
    let mut p = base_parser(prog);
    p.subparsers(
        "action",
        vec![
            (
                "scan",
                "Creates a baseline by scanning a repository for secrets.",
                scan_parser(format!("{prog} scan"), extras),
            ),
            (
                "audit",
                "Manually assesses a baseline to determine validity of secrets found.",
                audit_parser(format!("{prog} audit")),
            ),
        ],
    );
    p
}

pub fn hook_parser(prog: &str, extras: Extras) -> Parser {
    let mut p = base_parser(prog);
    p.add(Arg::positional("filenames").zero_or_more().help("Filenames to check."));
    p.add(Arg::option(&["--json"], "json").store_true().help("Print detect-secrets-hook output as JSON"));
    p.add(baseline_option("Explicitly ignore secrets through a baseline generated by `detect-secrets scan`"));
    add_plugin_options(&mut p);
    add_filter_options(&mut p, extras);
    p
}
