"""Collect every regex detect-secrets compiles, by recording `re.compile` while driving the package."""
import importlib
import inspect
import pkgutil
import re


def detect_secrets_patterns():
    """{(pattern, flags)}, with flags as passed to `re.compile`."""
    seen = {}
    original = re.compile

    def recording(pattern, flags=0):
        caller = inspect.currentframe().f_back.f_globals.get("__name__", "")
        if isinstance(pattern, str) and caller.startswith("detect_secrets"):
            seen[(pattern, int(flags))] = None
        return original(pattern, flags)

    re.compile = recording
    try:
        drive()
    finally:
        re.compile = original
    return list(seen)


def drive():
    import detect_secrets
    from detect_secrets.core.plugins.util import get_mapping_from_secret_type_to_class
    from detect_secrets.filters import allowlist, heuristic
    from detect_secrets.plugins.keyword import KeywordDetector
    from detect_secrets.settings import default_settings
    from detect_secrets.transformers import config, yaml
    from detect_secrets.util.code_snippet import CodeSnippet

    skipped = []
    for module in pkgutil.walk_packages(detect_secrets.__path__, "detect_secrets."):
        try:
            importlib.import_module(module.name)
        except (ImportError, SystemExit) as error:
            skipped.append(f"{module.name}: {error}")
    snippet = CodeSnippet(snippet=["x = 'AKIA'"], start_line=0, target_index=0)
    with default_settings():
        for cls in get_mapping_from_secret_type_to_class().values():
            cls()
        KeywordDetector(keyword_exclude="fake|example")
        for name in ("a.py", "a.yaml", "a.c", "a.sql", "a.vb", "a.html", "a.unknown"):
            allowlist.is_line_allowlisted(name, "x = 1  # pragma: allowlist secret", snippet)
        for value in vars(heuristic).values():
            if callable(value) and hasattr(value, "cache_info") and not inspect.signature(value).parameters:
                value()
    from detect_secrets.plugins import aws, cloudant, ibm_cos_hmac, softlayer

    for call in (
        lambda: aws.get_secret_access_keys(snippet),
        lambda: cloudant.find_account(snippet),
        lambda: softlayer.find_username(snippet),
        lambda: ibm_cos_hmac.find_access_key_id(snippet),
    ):
        try:
            call()
        except (TypeError, AttributeError):
            skipped.append("verify helper signature changed")
    # Function-local patterns that only run on real files.
    for module in (yaml, config):
        for literal in re.findall(r"re\.compile\(\s*r'([^']*)'", inspect.getsource(module)):
            exec(compile(f"import re; re.compile({literal!r})", module.__name__, "exec"),
                 {"__name__": module.__name__})
    if skipped:
        print("pattern collection skipped:", "; ".join(skipped))


if __name__ == "__main__":
    for pattern, flags in detect_secrets_patterns():
        print(flags, repr(pattern)[:160])
