"""Prints the context regexes and HTTP requests of detect-secrets' verifiers, for synthetic keys and a fixed clock.

Run with oracle/venv-plain/bin/python. Nothing is sent: `requests` is stubbed below the point where it builds a request.
"""
import datetime as real_datetime
import json
import re
from unittest import mock

import requests

from detect_secrets.plugins import aws, cloudant, ibm_cloud_iam, ibm_cos_hmac, mailchimp, slack, softlayer, stripe
from detect_secrets.plugins import telegram_token
from detect_secrets.plugins.base import RegexBasedDetector

NOW = real_datetime.datetime(2024, 2, 3, 4, 5, 6)


class Clock(real_datetime.datetime):
    @classmethod
    def utcnow(cls):
        return NOW


def patterns():
    seen = []
    original = re.compile

    def record(pattern, flags=0):
        compiled = original(pattern, flags)
        seen.append([compiled.pattern, compiled.flags & ~re.UNICODE])
        return compiled

    for function in (aws.get_secret_access_keys, cloudant.find_account, ibm_cos_hmac.find_access_key_id,
                     softlayer.find_username):
        with mock.patch.object(re, 'compile', record):
            function([])
        print(function.__name__, json.dumps(seen))
        seen.clear()


def send(self, request, **kwargs):
    headers = {k: v if isinstance(v, str) else v.decode() for k, v in request.headers.items()}
    for name in ('User-Agent', 'Accept-Encoding', 'Connection', 'Content-Length'):
        headers.pop(name, None)
    body = request.body.decode() if isinstance(request.body, bytes) else request.body
    print(json.dumps([request.method, request.url, headers, body]))
    response = requests.Response()
    response.status_code = 200
    response._content = b'{"ok": true}'
    return response


def main():
    patterns()
    fixed = mock.Mock(wraps=real_datetime, datetime=Clock)
    with mock.patch.object(requests.Session, 'send', send), mock.patch.object(aws, 'datetime', Clock), \
            mock.patch.object(ibm_cos_hmac, 'datetime', fixed):
        aws.AWSKeyDetector().verify('AKIA' + 'Z' * 16, ["x = '" + 'a' * 40 + "'"])
        cloudant.CloudantDetector().verify('b' * 24, ['cloudant_user = acct-1'])
        ibm_cloud_iam.IbmCloudIamDetector().verify('c' * 44)
        ibm_cos_hmac.IbmCosHmacDetector().verify('d' * 48, ['access_key_id = ' + 'e' * 32])
        mailchimp.MailchimpDetector().verify('f' * 32 + '-us12')
        slack.SlackDetector().verify('xoxb-1-a')
        slack.SlackDetector().verify('https://hooks.slack.com/services/' + 'Tx/By/z')
        softlayer.SoftlayerDetector().verify('g' * 64, ['sl_user = me@x.com'])
        stripe.StripeDetector().verify('rk_live_' + 'h' * 24)
        telegram_token.TelegramBotTokenDetector().verify('12345678:' + 'i' * 35)


main()
