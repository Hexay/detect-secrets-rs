# detect-secrets-rs

A Rust port of [Yelp detect-secrets](https://github.com/Yelp/detect-secrets) 1.5.0. It provides the same two programs,
`detect-secrets` and `detect-secrets-hook`, with the same options, output, exit codes and `.secrets.baseline` files.

The reference is detect-secrets 1.5.0 from PyPI on CPython 3.14.4 (Unicode 16) with PyYAML 6.0.5 on Linux.

## Build

    cargo build --release -p detect-secrets

Use a glibc target. Entropy is compared with a limit, so `ln` has to round the way it does for Python.

## Differences from upstream

- **Crashes.** Where upstream dies with a traceback, the port prints one line to stderr. Exit code and stdout match.
- **Custom plugins and filters** (`-p`, `-f`, or a baseline that names them) are Python code. The port then runs upstream
  instead, using `python3` or the interpreter in `DETECT_SECRETS_PYTHON`, which must have detect-secrets 1.5.0.
- **Optional extras.** Upstream enables `--word-list` and the gibberish filter when `pyahocorasick` and
  `gibberish-detector` are installed. Here, set `DETECT_SECRETS_EXTRAS=word_list,gibberish`.
- **Random upstream output.** `scan --string` shows one of several values that a plugin finds, chosen by Python's hash
  seed. The port always shows the last one. The order of filters in `-v` logs is similarly arbitrary.
- **Verification** sends each request once; upstream repeats it. TLS roots come from Mozilla's list, and
  `REQUESTS_CA_BUNDLE` and `.netrc` are ignored. Only the requests and verdicts are tested, never a live service.
- **Text that is not Unicode.** Lone surrogates and command-line arguments that are not UTF-8 are not preserved.
- **Regexes** given as options support Python's syntax except `\N{NAME}`.
- **Recursive YAML** such as `&a [*a]` makes upstream loop forever. The port stops with an error.

## Layout

| Crate | Port of |
|---|---|
| `pycompat` | `str`, `json`, `os.path` and float formatting |
| `pyre` | `re` |
| `pyargparse` | `argparse` and `textwrap` |
| `pyini`, `pyyaml` | `configparser` and PyYAML, each with the upstream transformer built on it |
| `detect-secrets` | detect-secrets |

`plugins/prefilter.rs` is why scans are fast: it finds the text that each plugin's matches must contain, in one pass over
the line, and only runs the plugins that are left.

## Checking parity

`oracle/venv-plain` holds `detect-secrets==1.5.0`; `oracle/venv` adds `pyahocorasick` and `gibberish-detector`.

| Command | Compares |
|---|---|
| `tools/parity_options.py oracle`, then `compare` | options, hook, baselines and audit on a fixture |
| `tools/parity_corpus.py oracle`, then `compare` | full scans of every repository in the corpus |
| `tools/parity_corpus.py self --reference BINARY` | the port with an older build of itself |
| `tools/{pyre_fuzz,pyyaml_diff,pyini_diff,argparse_diff}.py` | each ported library with Python's |
| `cargo test -p detect-secrets -- --ignored` | the prefilter with unfiltered plugins; see `prefilter.rs` |

`tools/bench.py REPO...` measures CPU, wall time and memory for both programs, workers included.
