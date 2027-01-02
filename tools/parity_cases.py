"""Option combinations for parity_options.py. A case is a list of steps run in one fresh copy of the fixture.

A step is (program, arguments, options); options are `to` (stdout goes to this file), `stdin` and `env`.
"""
BASELINE = '.secrets.baseline'


# `--string` reports one of several values that a plugin finds, picked by set order.
ORDER_DEPENDENT = {'string_9', 'string_stdin_9'}


def scan(*args, **options):
    return 'scan', ['scan', *args], options


def audit(*args, **options):
    return 'scan', ['audit', *args], options


def hook(*args, **options):
    return 'hook', list(args), options


def git(*args):
    return 'git', list(args), {}


def edit(path, old, new):
    return 'edit', [path, old, new], {}


NEW = scan('-n', to=BASELINE)
EMPTY = scan('-n', 'made/clean.txt', to=BASELINE)
STAGE = git('add', '-A')
HOOK_FILES = ['upstream/files/file_with_secrets.py', 'upstream/config.env', 'made/mixed.py', 'made/clean.txt']
STRINGS = [
    'AKIAIOSFODNN7EXAMPLZ', 'password = "hunter2hunter2"', '"c3VwZXIgbG9uZyBzdHJpbmcgc2hvdWxkIGNhdXNlIGVub3VnaCBlbnRyb3B5"',
    '2b00042f7481c7b056c4b410d28f33cf', '12345', 'aaaa', 'password: "x"  # pragma: allowlist secret', 'é"ünïcode"', '-',
    'https://user:s3cr3tpw@example.com', '0123456789abcdef', '  spaced  ', "'0011223344556677'", '1', '{template}',
]


def scans():
    simple = {
        'plain': [], 'slim': ['--slim'], 'all_files': ['--all-files'], 'cores1': ['made'], 'one_file': ['made/mixed.py'],
        'two_files': ['made/mixed.py', 'made/app.yaml'], 'subdir': ['upstream'], 'two_dirs': ['made', 'upstream'],
        'missing_path': ['nope'], 'dot_slash': ['./made'], 'abs_all': ['--all-files', 'made', 'sampled'],
        'force': ['--force-use-all-plugins'], 'b64_3': ['--base64-limit', '3'], 'hex_2_5': ['--hex-limit', '2.5'],
        'b64_0': ['--base64-limit', '0'], 'limits_bad': ['--hex-limit', '9'],
        'limit_disabled': ['--disable-plugin', 'HexHighEntropyString', '--hex-limit', '2'],
        'no_keyword': ['--disable-plugin', 'KeywordDetector', '--disable-plugin', 'AWSKeyDetector'],
        'disable_unknown': ['--disable-plugin', 'Nope'],
        'exclude_files': ['--exclude-files', r'made/.*\.py$', '--exclude-files', 'upstream'],
        'exclude_lines': ['--exclude-lines', '(?i)password', '--exclude-lines', r'\bkey\b'],
        'exclude_secrets': ['--exclude-secrets', '^[a-z]+$', '--exclude-secrets', '(?P<q>.)(?P=q)'],
        'bad_regex': ['--exclude-lines', '('], 'bad_regex_file': ['--exclude-files', '*'],
        'disable_filter': ['--disable-filter', 'detect_secrets.filters.heuristic.is_sequential_string'],
        'disable_allowlist': ['--disable-filter', 'detect_secrets.filters.allowlist.is_line_allowlisted'],
        'disable_default': ['--disable-filter', 'detect_secrets.filters.common.is_invalid_file'],
        'disable_non_text': ['--disable-filter', 'detect_secrets.filters.heuristic.is_non_text_file', 'made'],
        'disable_unknown_filter': ['--disable-filter', 'nope.nope'],
        'filter_dup': ['--filter', 'detect_secrets.filters.heuristic.is_uuid'],
        'filter_not_function': ['--filter', 'detect_secrets.filters.heuristic.os'],
        'filter_builtin': ['--filter', 'detect_secrets.filters.heuristic.is_lock_file'],
        'filter_no_dot': ['--filter', 'nodots'],
        'allowlisted': ['--only-allowlisted'], 'allowlisted_dir': ['--only-allowlisted', 'made'],
        'allowlisted_empty': ['--only-allowlisted', 'made/empty.txt', 'made/mixed.py'],
        'list_plugins': ['--list-all-plugins'], 'root_abs': ['-C', '{repo}/made'], 'root_file': ['made/binary.bin'],
    }
    out = {}
    for name, args in simple.items():
        if '-C' in args:
            index = args.index('-C')
            step = ('scan', [*args[index:index + 2], 'scan', '-n', *args[:index], *args[index + 2:]], {})
        else:
            step = scan('-n', *args)
        out[f'scan_{name}'] = [step]
    out['scan_cores_0'] = [('scan', ['-c', '0', 'scan', '-n'], {})]
    out['scan_cores_negative'] = [('scan', ['-c', '-1', 'scan', '-n'], {})]
    out['scan_from_subdir'] = [('scan', ['scan', '-n'], {'cwd': 'made'})]
    out['scan_parent_from_subdir'] = [('scan', ['scan', '-n', '..'], {'cwd': 'made'})]
    out['scan_only_verified_none'] = [scan('--only-verified', 'made/clean.txt')]
    for i, text in enumerate(STRINGS):
        out[f'string_{i}'] = [scan('-n', '--string', text)] if text != '-' else [scan('-n', '--string', stdin='ab\n')]
        out[f'string_stdin_{i}'] = [scan('-n', '--string', stdin=text + '\nsecond line\n')]
    out['string_empty_stdin'] = [scan('-n', '--string', stdin='')]
    out['string_limits'] = [scan('-n', '--hex-limit', '1', '--string', "'0011223344556677'")]
    return out


def baselines():
    rescan = scan('-n', '--baseline', BASELINE)
    out = {
        'rescan': [NEW, rescan],
        'rescan_options': [scan('-n', '--hex-limit', '2', '--disable-plugin', 'KeywordDetector', to=BASELINE), rescan],
        'rescan_force': [scan('-n', '--disable-plugin', 'KeywordDetector', to=BASELINE),
                         scan('-n', '--baseline', BASELINE, '--force-use-all-plugins')],
        'rescan_force_filters': [scan('-n', '--exclude-lines', 'password', to=BASELINE),
                                 scan('-n', '--baseline', BASELINE, '--force-use-all-plugins')],
        'rescan_slim': [scan('-n', '--slim', to=BASELINE), rescan],
        'rescan_verify_flag': [NEW, scan('--baseline', BASELINE, '--exclude-files', '.*')],
        'baseline_missing': [scan('-n', '--baseline', 'nope')],
        'baseline_not_json': [scan('-n', '--baseline', 'made/clean.txt')],
        'baseline_no_version': [scan('-n', '--baseline', 'made/no_version.json')],
        'baseline_newer': [NEW, edit(BASELINE, '"version": "1.5.0"', '"version": "9.0.0"'), rescan],
        'baseline_unknown_plugin': [NEW, edit(BASELINE, 'AWSKeyDetector', 'NopeDetector'), rescan],
        'baseline_labelled': [NEW, edit(BASELINE, '"is_verified": false,', '"is_verified": false, "is_secret": true,'),
                              rescan],
    }
    for name in ('v0_11', 'v0_12', 'v0_14', 'v1_0'):
        out[f'upgrade_{name}'] = [scan('-n', '--baseline', f'made/{name}.json')]
        out[f'upgrade_hook_{name}'] = [STAGE, hook('--baseline', f'made/{name}.json', *HOOK_FILES)]
        out[f'upgrade_stats_{name}'] = [audit('--stats', f'made/{name}.json')]
    return out


def hooks():
    check = hook('-n', '--baseline', BASELINE, *HOOK_FILES)
    clean = hook('-n', '--baseline', BASELINE, 'made/clean.txt')
    shift = edit('made/mixed.py', 'import os', 'import os\n\n')
    return {
        'hook_plain': [hook('-n', *HOOK_FILES)],
        'hook_json': [hook('-n', '--json', *HOOK_FILES)],
        'hook_no_files': [hook('-n')],
        'hook_clean': [hook('-n', 'made/clean.txt')],
        'hook_missing': [hook('-n', 'nope.py')],
        'hook_color': [hook('-n', *HOOK_FILES, env={'CLICOLOR_FORCE': '1'})],
        'hook_team': [hook('-n', *HOOK_FILES, env={'DETECT_SECRETS_SECURITY_TEAM': 'the very long team name ' * 5})],
        'hook_known': [NEW, STAGE, check],
        'hook_unstaged': [NEW, STAGE, edit(BASELINE, '1.5.0', '1.4.0'), check],
        'hook_moved_lines': [NEW, STAGE, shift, check],
        'hook_removed': [NEW, STAGE, edit('made/mixed.py', 'hunter2hunter2', '{x}'), check],
        'hook_new_secret': [scan('-n', 'upstream', to=BASELINE), STAGE, check],
        'hook_new_secret_json': [scan('-n', 'upstream', to=BASELINE), STAGE, hook('-n', '--json', *check[1][1:])],
        'hook_slim': [scan('-n', '--slim', to=BASELINE), STAGE, shift, check],
        'hook_old_version': [NEW, edit(BASELINE, '"version": "1.5.0"', '"version": "1.4.0"'), STAGE, check],
        'hook_empty': [EMPTY, STAGE, clean],
        'hook_empty_old_version': [EMPTY, edit(BASELINE, '"version": "1.5.0"', '"version": "1.4.0"'), STAGE, clean],
        'hook_empty_unstaged': [EMPTY, STAGE, edit(BASELINE, '"version": "1.5.0"', '"version": "1.4.0"'), clean],
        'hook_empty_new_secret': [EMPTY, STAGE, check],
        'hook_empty_new_secret_json': [EMPTY, STAGE, hook('-n', '--json', *check[1][1:])],
        'hook_backslash': [hook('-n', 'made\\mixed.py')],
        'hook_root': [('hook', ['-C', '{repo}', '-n', 'made/mixed.py'], {})],
    }


def audits():
    two = [NEW, scan('-n', '--hex-limit', '2', '--disable-plugin', 'KeywordDetector', to='new.json')]
    force = {'env': {'CLICOLOR_FORCE': '1', 'TERM': 'xterm'}}
    label = audit(BASELINE, stdin='y\nn\ns\nb\nn\nx\n\nNo\nq\n')
    out = {
        'label_some': [NEW, label],
        'label_all_yes': [NEW, audit(BASELINE, stdin='y\n' * 2000)],
        'label_color': [NEW, audit(BASELINE, stdin='s\n' * 60 + 'q\n', **force)],
        'label_eof': [NEW, audit(BASELINE, stdin='y\n')],
        'label_quit': [NEW, audit(BASELINE, stdin='q\n')],
        'label_changed_file': [NEW, edit('made/mixed.py', 'hunter2hunter2', 'changed-value'),
                               audit(BASELINE, stdin='s\n' * 2000)],
        'label_slim': [scan('-n', '--slim', to=BASELINE), audit(BASELINE, stdin='q\n')],
        'label_disabled_plugin': [NEW, edit(BASELINE, '"name": "KeywordDetector"', '"name": "NopeDetector"'),
                                  audit(BASELINE, stdin='s\n' * 30 + 'q\n')],
        'audit_missing': [audit('nope')], 'audit_invalid': [audit('made/no_version.json')],
        'audit_two': [audit('a', 'b')], 'audit_none': [audit()],
        'diff': [*two, audit('--diff', BASELINE, 'new.json', stdin='s\nb\ns\n' + 's\n' * 2000)],
        'diff_color': [*two, audit('--diff', BASELINE, 'new.json', stdin='s\n' * 50 + 'q\n', **force)],
        'diff_reverse': [*two, audit('--diff', 'new.json', BASELINE, stdin='s\n' * 2000)],
        'diff_same': [NEW, audit('--diff', BASELINE, BASELINE)], 'diff_one': [NEW, audit('--diff', BASELINE)],
        'diff_slim': [scan('-n', '--slim', to=BASELINE), NEW[:2] + ({'to': 'new.json'},),
                      audit('--diff', BASELINE, 'new.json')],
    }
    for flags in (['--stats'], ['--stats', '--json'], ['--report'], ['--report', '--only-real'],
                  ['--report', '--only-false']):
        name = ''.join(flags).replace('--', '_').replace('-', '')
        out[f'audit{name}'] = [NEW, audit(*flags, BASELINE)]
        out[f'audit_labelled{name}'] = [NEW, label, audit(*flags, BASELINE)]
    return out


def extras():
    """Run against an upstream that has the word_list and gibberish extras installed."""
    words = ['--word-list', 'upstream/word_list.txt']
    model = ['--gibberish-model', 'made/tiny.model']
    rescan = scan('-n', '--baseline', BASELINE)
    out = {
        'plain': [scan('-n')], 'words': [scan('-n', *words)], 'words_missing': [scan('-n', '--word-list', 'nope')],
        'words_empty': [scan('-n', '--word-list', 'made/empty.txt')],
        'limit': [scan('-n', '--gibberish-limit', '2.5')], 'limit_0': [scan('-n', '--gibberish-limit', '0')],
        'model': [scan('-n', *model)], 'model_bad': [scan('-n', '--gibberish-model', 'made/clean.txt')],
        'rescan': [scan('-n', *words, *model, to=BASELINE), rescan],
        'rescan_changed_words': [scan('-n', *words, to=BASELINE), edit('upstream/word_list.txt', 'TESTPASS', '2b00042f'), rescan],
        'rescan_changed_model': [scan('-n', *model, to=BASELINE), edit('made/tiny.model', '3', '4'), rescan],
        'string': [scan('-n', *words, '--string', 'password = "hunter2hunter2"')], 'help': [scan('--help')],
        'hook': [hook('-n', *words, *HOOK_FILES)],
        'label': [scan('-n', *words, to=BASELINE), audit(BASELINE, stdin='y\nq\n')],
        'diff': [scan('-n', *words, to=BASELINE), scan('-n', 'made', to='new.json'),
                 audit('--diff', BASELINE, 'new.json', stdin='s\n' * 500)],
    }
    return {f'extras_{name}': steps for name, steps in out.items()}


def custom():
    """Python plugins and filters, which the port hands over to upstream."""
    plugin = ['-p', 'upstream/../made/plugin.py']
    keep = '--filter', 'made/filters.py::is_short'
    old = edit(BASELINE, '"version": "1.5.0"', '"version": "1.5.0" ')
    return {
        'custom_plugin': [scan('-n', *plugin, 'made')],
        'custom_plugin_list': [scan('-n', *plugin, '--list-all-plugins')],
        'custom_filter': [scan('-n', *keep, 'made')], 'custom_filter_module': [scan('-n', '-f', 'os.path.isfile', 'made')],
        'custom_filter_no_module': [scan('-n', '-f', 'no_such_module.fn', 'made')],
        'custom_rescan': [scan('-n', *plugin, *keep, to=BASELINE), old, scan('-n', '--baseline', BASELINE)],
        'custom_audit': [scan('-n', *plugin, to=BASELINE), audit(BASELINE, stdin='y\nq\n')],
        'custom_hook': [hook('-n', *plugin, *HOOK_FILES)],
    }


def offline():
    """Verification stays on, but the network is unreachable, so every secret is unverified."""
    return {
        'offline_scan': [scan('made', 'upstream')], 'offline_only_verified': [scan('--only-verified', 'made', 'upstream')],
        'offline_hook': [hook(*HOOK_FILES)], 'offline_string': [scan('--string', 'AKIAIOSFODNN7EXAMPLZ')],
        'offline_string_slack': [scan('--string', 'xoxb-123456789012-abcdefabcdef')],
        'offline_string_only_verified': [scan('--only-verified', '--string', 'xoxb-123456789012-abcdefabcdef')],
        'offline_rescan': [scan('made', to=BASELINE), scan('--baseline', BASELINE, 'made')],
        'offline_report': [scan('made', to=BASELINE), audit('--report', BASELINE)],
    }


def cases():
    return {**scans(), **baselines(), **hooks(), **audits(), **extras(), **custom(), **offline()}
