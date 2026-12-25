//! `--filter`: judging custom filter paths without importing Python modules.

use super::post::argument_error;
use crate::crash::{Result, Stop};

struct Module {
    path: &'static str,
    filters: &'static [&'static str],
    /// Functions that are not filters, which only Python can be asked to call as one.
    helpers: &'static [&'static str],
    /// Everything else in the module's namespace, including `lru_cache` wrappers.
    others: &'static [&'static str],
}

const MODULES: &[Module] = &[
    Module {
        path: "detect_secrets.filters.allowlist",
        filters: &["is_line_allowlisted"],
        helpers: &["_get_allowlist_regexes_for_file", "lru_cache"],
        others: &[
            "CodeSnippet",
            "Dict",
            "Iterable",
            "List",
            "Pattern",
            "Tuple",
            "__builtins__",
            "__cached__",
            "__doc__",
            "__file__",
            "__loader__",
            "__name__",
            "__package__",
            "__spec__",
            "_get_comment_tuples",
            "_get_file_to_index_dict",
            "get_allowlist_regexes",
            "os",
            "re",
        ],
    },
    Module {
        path: "detect_secrets.filters.common",
        filters: &["is_baseline_file", "is_ignored_due_to_verification_policies", "is_invalid_file"],
        helpers: &["call_function_with_arguments", "cast", "get_caller_path", "lru_cache"],
        others: &[
            "CodeSnippet",
            "Plugin",
            "VerifiedResult",
            "__builtins__",
            "__cached__",
            "__doc__",
            "__file__",
            "__loader__",
            "__name__",
            "__package__",
            "__spec__",
            "_get_baseline_filename",
            "_get_verification_policy",
            "get_settings",
            "os",
            "requests",
        ],
    },
    Module {
        path: "detect_secrets.filters.regex",
        filters: &["should_exclude_file", "should_exclude_line", "should_exclude_secret"],
        helpers: &["get_caller_path", "lru_cache"],
        others: &[
            "List",
            "Pattern",
            "__builtins__",
            "__cached__",
            "__doc__",
            "__file__",
            "__loader__",
            "__name__",
            "__package__",
            "__spec__",
            "_get_file_exclusion_regex",
            "_get_line_exclusion_regex",
            "_get_secret_exclusion_regex",
            "get_settings",
            "re",
        ],
    },
    Module {
        path: "detect_secrets.filters.heuristic",
        filters: &[
            "is_indirect_reference",
            "is_likely_id_string",
            "is_lock_file",
            "is_non_text_file",
            "is_not_alphanumeric_string",
            "is_potential_uuid",
            "is_prefixed_with_dollar_sign",
            "is_sequential_string",
            "is_swagger_file",
            "is_templated_secret",
        ],
        helpers: &["lru_cache"],
        others: &[
            "BasePlugin",
            "IGNORED_FILE_EXTENSIONS",
            "Optional",
            "Pattern",
            "RegexBasedDetector",
            "__builtins__",
            "__cached__",
            "__doc__",
            "__file__",
            "__loader__",
            "__name__",
            "__package__",
            "__spec__",
            "_get_id_detector_regex",
            "_get_indirect_reference_regex",
            "_get_swagger_regex",
            "_get_uuid_regex",
            "os",
            "re",
            "string",
        ],
    },
];

/// `_raise_if_custom_filter_path_is_invalid`.
pub fn check_custom_filter(path: &str) -> Result<()> {
    let needs_python = || Err(Stop::NeedsPython(format!("custom filter `{path}`")));
    if path.starts_with("file://") {
        return needs_python();
    }
    let Some((module_path, function)) = path.rsplit_once('.') else {
        return argument_error("Invalid Python module path for custom filter.");
    };
    let Some(module) = MODULES.iter().find(|m| m.path == module_path) else { return needs_python() };
    if module.filters.contains(&function) {
        Ok(())
    } else if module.helpers.contains(&function) {
        needs_python()
    } else if module.others.contains(&function) {
        argument_error(format!("{path} is not a filter function."))
    } else {
        argument_error(format!("No filter function named `{function}` found in \"{module_path}\"."))
    }
}
