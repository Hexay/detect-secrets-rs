# detect-secrets-rs

[![test](https://github.com/Hexay/detect-secrets-rs/actions/workflows/test.yml/badge.svg)](https://github.com/Hexay/detect-secrets-rs/actions/workflows/test.yml)

A fast, drop-in Rust port of [Yelp's detect-secrets](https://github.com/Yelp/detect-secrets) 1.5.0. It has the same
commands, options and output, and reads and writes the same `.secrets.baseline` files.

<p align="center">
  <img src="https://raw.githubusercontent.com/Hexay/detect-secrets-rs/main/docs/benchmark.svg"
       alt="Scan time and peak memory on six repositories. Python takes 4.3 to 34 seconds and 91 to 340 MB; Rust takes 0.02 to 0.17 seconds and 4 to 47 MB."
       width="880">
</p>

- **Scans are about 200–500x faster** and use 7–24x less memory on these six repositories.
- **The pre-commit hook takes 0.5 ms** on one small file, instead of 98 ms.
- **Output is identical** to Python's on 133 open-source repositories (390,691 files, 96,014 findings), apart from the
  timestamp.

<sub>Median of 3 runs with 4 worker processes or threads, `scan --no-verify`, Ryzen 7 9700X, CPython 3.14. Time and
memory come from separate runs, on a machine that was also doing other work, so treat the ratios as approximate. [Data](https://github.com/Hexay/detect-secrets-rs/blob/main/docs/benchmark.json)</sub>

## Install

    pip install detect-secrets-rs

Or use `uv tool install detect-secrets-rs`, or download the programs from the
[latest release](https://github.com/Hexay/detect-secrets-rs/releases/latest). There are builds for Linux (glibc 2.28 or
later), macOS and Windows.

This installs `detect-secrets` and `detect-secrets-hook`, the same names that the Python package uses, so keep the two
in separate environments.

## Use

    detect-secrets scan > .secrets.baseline
    detect-secrets audit .secrets.baseline
    git diff --staged --name-only -z | xargs -0 detect-secrets-hook --baseline .secrets.baseline

As with the original, a scan checks some of the secrets it finds against the service they belong to. Add `--no-verify`
to stay offline.

With [pre-commit](https://pre-commit.com):

```yaml
- repo: local
  hooks:
    - id: detect-secrets
      name: Detect secrets
      entry: detect-secrets-hook --baseline .secrets.baseline
      language: python
      additional_dependencies: [detect-secrets-rs==0.1.1]
```

The [original documentation](https://github.com/Yelp/detect-secrets#readme) covers everything else.

## Differences from the original

- **Custom plugins and filters** are Python code, so those runs are handed to the original. That needs detect-secrets
  1.5.0 installed for `python3`, or for the interpreter named in `DETECT_SECRETS_PYTHON`.
- **Word list and gibberish filters** are enabled with `DETECT_SECRETS_EXTRAS=word_list,gibberish`, not by installing
  packages.
- **Verification** has not been tested against live services, only against the requests that the original builds. It
  ignores `REQUESTS_CA_BUNDLE` and `.netrc`.
- **Crashes** print one line instead of a traceback, with the same exit code.
- **`scan --string`** can find several values with one plugin. The original shows one at random; this shows the last.
- **Windows:** files are read as UTF-8, as Python does with `PYTHONUTF8=1`. Usage messages say `detect-secrets`, not the
  path of the Python launcher.
- **Rare input:** `\N{NAME}` in regexes and arguments that are not UTF-8 are unsupported. Recursive YAML, which hangs
  the original, stops with an error.

## How it works

The output can only match if Python's own behaviour does, so the workspace includes ports of the parts that
detect-secrets relies on.

| Crate | Port of |
|---|---|
| `detect-secrets` | detect-secrets |
| `pyre` | `re` |
| `pyargparse` | `argparse` |
| `pyini`, `pyyaml` | `configparser` and PyYAML |
| `pycompat` | `str`, `json`, `os.path` and float formatting |

Most of the speed comes from [one pass over each line](https://github.com/Hexay/detect-secrets-rs/blob/main/crates/detect-secrets/src/plugins/prefilter.rs) that rules out
the detectors that cannot match it.

## Development

    cargo test --workspace

CI also compares the port with Python on Linux, macOS and Windows, using ten repositories and every option case. To run
the parity tools yourself, you need `detect-secrets==1.5.0` in a virtual environment at
`oracle/venv-plain`, a second one at `oracle/venv` that adds `pyahocorasick` and `gibberish-detector`, and repositories
to scan in `work/corpus` or `DETECT_SECRETS_CORPUS`. `tools/small_corpus.py` clones the ten that CI uses.

| Command | Compares |
|---|---|
| `tools/parity_corpus.py oracle`, then `compare` | full scans of every repository |
| `tools/parity_options.py oracle`, then `compare` | options, hook, baselines and audit |
| `tools/{pyre_fuzz,pyyaml_diff,pyini_diff,argparse_diff}.py` | each library port, with real and random input |
| `tools/bench.py`, then `tools/chart.py` | speed and memory, and redraws the chart |

## License

[Apache 2.0](https://github.com/Hexay/detect-secrets-rs/blob/main/LICENSE), like the original. [NOTICE](https://github.com/Hexay/detect-secrets-rs/blob/main/NOTICE) lists the other projects this derives from. This is an
unofficial port and is not affiliated with Yelp.
