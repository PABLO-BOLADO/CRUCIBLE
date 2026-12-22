"""vaultsim HTTP test double (W4): session auth, batch/job load, /vobjects and VQL readback.

The tests exercise the public Vault REST shapes used by ``crates/crucible-load`` (``edc_api.rs``
and ``vault_objects.rs``) against a scratch copy of ``V_vault/vault.db``. Every server binds
127.0.0.1 on an ephemeral port and is stopped at the end of the test.
"""

from __future__ import annotations

import json
import sqlite3
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import Request, urlopen

import pytest

from vaultsim.http_api import VaultApiServer

USER = "migration.user"
PASSWORD = "secret"
SITE = "001"
SUBJ1 = "HTTP-001-0001"
SUBJ2 = "HTTP-001-0002"


class Client:
    def __init__(self, server: VaultApiServer):
        self.srv = server
        self.sid = None

    def request(self, method: str, path: str, *, body=None, form=None, headers=None, auth=True):
        hdrs = dict(headers or {})
        data = None
        if body is not None:
            data = json.dumps(body).encode("utf-8")
            hdrs.setdefault("Content-Type", "application/json")
        elif form is not None:
            data = urlencode(form).encode("utf-8")
            hdrs.setdefault("Content-Type", "application/x-www-form-urlencoded")
        if auth and self.sid:
            hdrs.setdefault("Authorization", self.sid)
        req = Request(self.srv.base_url + path, data=data, headers=hdrs, method=method)
        try:
            with urlopen(req, timeout=10) as r:
                return r.status, json.loads(r.read().decode("utf-8")), dict(r.headers.items())
        except HTTPError as e:
            return e.code, json.loads(e.read().decode("utf-8")), dict(e.headers.items())

    def login(self) -> dict:
        status, body, _ = self.request("POST", "/api/26.1/auth", form={"username": USER, "password": PASSWORD},
                                       auth=False)
        assert status == 200, body
        self.sid = body["sessionId"]
        return body

    def vql(self, q: str, *, method="GET", pagesize_header=False, next_page=None):
        hdrs = {}
        if pagesize_header:
            hdrs["X-VaultAPI-DescribeQuery"] = "true"
        if method == "GET":
            params = {"q": q}
            if next_page:
                params["next_page"] = next_page
            status, body, resp_hdrs = self.request("GET", "/api/26.1/query?" + urlencode(params), headers=hdrs)
        else:
            params = {"q": q}
            if next_page:
                params["next_page"] = next_page
            status, body, resp_hdrs = self.request("POST", "/api/26.1/query", form=params, headers=hdrs)
        return status, body, resp_hdrs


@pytest.fixture()
def srv(vault_copy):
    server = VaultApiServer(vault_copy, users={USER: PASSWORD}, vault_id="vault-test")
    server.start()
    try:
        yield server
    finally:
        server.stop()


@pytest.fixture()
def cli(srv):
    c = Client(srv)
    c.login()
    return c


def _h(headers: dict, name: str):
    for k, v in headers.items():
        if k.lower() == name.lower():
            return v
    return None


def _items(q: dict) -> dict:
    return {k: {"value": v} for k, v in q.items()}


def _dm_items():
    return {
        "RFICDAT": {"value": "2024-04-01"},
        "BRTHDAT": {"value": "1970-06-15"},
        "AGE": {"value": "54"},
        "AGEU": {"value": "YEARS"},
        "SEX": {"value": "F"},
        "RACE": {"value": "WHITE"},
        "COUNTRY": {"value": "USA"},
    }


def _vs_items(sysbp="120", diabp="80"):
    # WireValue::Unit.to_json() is {"value": "...", "unit": "..."} inside the ItemValue's "value"
    return {
        "VSPERF": {"value": "Y"},
        "VSORRES_SYSBP": {"value": {"value": sysbp, "unit": "MMHG"}},
        "VSORRES_DIABP": {"value": {"value": diabp, "unit": "MMHG"}},
        "VSORRES_TEMP": {"value": {"value": "36.8", "unit": "C"}},
        "VSORRES_WEIGHT": {"value": {"value": "80.0", "unit": "KG"}},
        "VSORRES_HEIGHT": {"value": {"value": "175.0", "unit": "CM"}},
    }


def test_server_only_binds_127_0_0_1(vault_copy):
    with pytest.raises(ValueError):
        VaultApiServer(vault_copy, host="0.0.0.0")
    with pytest.raises(ValueError):
        VaultApiServer(vault_copy, host="localhost")
    server = VaultApiServer(vault_copy, port=0)
    try:
        assert server.server_address[0] == "127.0.0.1"
        assert server.port > 0
        assert server.base_url.startswith("http://127.0.0.1:")
    finally:
        server.close()


def test_auth_get_post_keepalive_and_session_headers(srv):
    c = Client(srv)
    status, body, headers = c.request("POST", "/api/26.1/auth",
                                      form={"username": USER, "password": PASSWORD}, auth=False)
    assert status == 200
    assert body["responseStatus"] == "SUCCESS"
    assert body["sessionId"] and body["userId"] == USER
    assert body["vaultIds"] == ["vault-test"] and body["vaultId"] == "vault-test"
    assert _h(headers, "X-VaultAPI-BurstLimit") == "2000"
    assert int(_h(headers, "X-VaultAPI-BurstLimitRemaining")) >= 0
    assert _h(headers, "X-VaultAPI-ResponseDelay") == "0"
    assert _h(headers, "Content-Type").startswith("application/json")
    sid = body["sessionId"]

    # GET /auth with query parameters is accepted too (docs/09 §2 verb conflict)
    status, body2, _ = c.request("GET", "/api/26.1/auth?" + urlencode({"username": USER, "password": PASSWORD}),
                                 auth=False)
    assert status == 200 and body2["sessionId"] != sid

    status, err, _ = c.request("POST", "/api/26.1/auth", form={"username": USER, "password": "bad"}, auth=False)
    assert status == 401 and err["responseStatus"] == "FAILURE"
    assert err["errors"][0]["type"] == "INVALID_CREDENTIALS"

    status, err, _ = c.request("POST", "/api/26.1/keep-alive", auth=False)
    assert status == 401 and err["errors"][0]["type"] == "INVALID_SESSION_ID"

    # raw session id and Bearer both work
    status, ka, _ = c.request("POST", "/api/26.1/keep-alive", auth=False, headers={"Authorization": sid})
    assert status == 200 and ka["sessionId"] == sid
    status, ka, _ = c.request("POST", "/api/26.1/keep-alive", auth=False,
                              headers={"Authorization": f"Bearer {sid}"})
    assert status == 200 and ka["responseStatus"] == "SUCCESS"
    status, err, _ = c.request("GET", "/api/26.1/query?q=SELECT+*+FROM+subject", auth=False,
                               headers={"Authorization": "session-999999"})
    assert status == 401 and err["errors"][0]["type"] == "INVALID_SESSION_ID"


def test_auth_rate_limit_fails_over_twenty_logins_per_minute(vault_copy):
    server = VaultApiServer(vault_copy, users={USER: PASSWORD}, login_limit=2)
    server.start()
    try:
        c = Client(server)
        statuses = []
        for _ in range(3):
            status, body, _ = c.request("POST", "/api/26.1/auth",
                                        form={"username": USER, "password": PASSWORD}, auth=False)
            statuses.append(status)
            if status == 429:
                assert body["errors"][0]["type"] == "LOGIN_RATE_LIMIT"
        assert statuses == [200, 200, 429]
    finally:
        server.stop()


def test_clinical_calls_jobs_and_vql_readback(cli):
    # create subjects: 1 to 100, first event group/event created without a date
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/subjects",
                                  body={"site": SITE, "subjects": [SUBJ1, SUBJ2]})
    assert status == 200 and body["responseStatus"] == "SUCCESS"
    assert [r["status"] for r in body["results"]] == ["SUCCESS:CREATED", "SUCCESS:CREATED"]
    assert body["jobId"].startswith("JOB-") and body["jobStatus"] == "COMPLETED"
    job_id = body["jobId"]
    status, job, _ = cli.request("GET", f"/api/26.1/clinicaldata/jobs/{job_id}")
    assert status == 200 and job["status"] == "COMPLETED" and len(job["results"]) == 2
    # idempotent repeat: SUCCESS:UPDATED, no duplicate row
    status, body2, _ = cli.request("POST", "/api/26.1/clinicaldata/subjects",
                                   body={"site": SITE, "subjects": [SUBJ1]})
    assert status == 200 and body2["results"][0]["status"] == "SUCCESS:UPDATED"
    status, out, _ = cli.vql(f"SELECT site, subject, status FROM subject WHERE subject = '{SUBJ1}'")
    assert status == 200 and out["responseDetails"]["total"] == 1
    assert out["data"][0]["status"] == "enrolled"

    # event dates: valid, repeat, invalid date, unknown site
    ev = {"site": SITE, "subject": SUBJ1, "event_group": "BL", "event_group_seq": 1, "event": "BL",
          "date": "2024-05-01"}
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/events/dates", body={"events": [ev]})
    assert status == 200 and body["results"][0]["status"] == "SUCCESS:CREATED"
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/events/dates", body={"events": [ev]})
    assert body["results"][0]["status"] == "SUCCESS:UPDATED"
    bad = {**ev, "date": "2024-13-99"}
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/events/dates",
                                  body={"events": [bad, {**ev, "site": "999"}]})
    assert body["results"][0]["status"] == "FAILURE" and body["results"][0]["message"] == "DATE_INVALID"
    assert body["results"][1]["status"] == "FAILURE" and body["results"][1]["message"] == "SITE_NOT_FOUND"

    # set form data DM on SCR
    dm_form = {"site": SITE, "subject": SUBJ1, "event_group": "SCR", "event_group_seq": 1, "event": "SCR",
               "form": "DM", "form_seq": 1, "externally_owned": True, "items": _dm_items()}
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/forms/data", body={"forms": [dm_form]})
    assert status == 200 and body["results"][0]["status"] == "SUCCESS:CREATED"
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/forms/data", body={"forms": [dm_form]})
    assert body["results"][0]["status"] == "SUCCESS:UPDATED"

    # set VS on BL with unit codes (WireValue Unit)
    vs_form = {"site": SITE, "subject": SUBJ1, "event_group": "BL", "event_group_seq": 1, "event": "BL",
               "form": "VS", "form_seq": 1, "externally_owned": False, "items": _vs_items()}
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/forms/data", body={"forms": [vs_form]})
    assert status == 200 and body["results"][0]["status"] == "SUCCESS:CREATED"

    # per-form failures write nothing
    bad_form = {**dm_form, "items": {"SEX": {"value": "X"}}}
    wrong_event = {**dm_form, "event": "BL", "event_group": "BL", "event_group_seq": 1}
    unknown_item = {**dm_form, "items": {"NOT_AN_ITEM": {"value": "1"}}}
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/forms/data",
                                  body={"forms": [bad_form, wrong_event, unknown_item]})
    assert status == 200
    assert body["results"][0]["status"] == "FAILURE"
    assert "VALUE_INVALID: SEX: CODELIST_CODE_UNKNOWN" in body["results"][0]["message"]
    assert body["results"][1]["status"] == "FAILURE" and body["results"][1]["message"] == "FORM_NOT_IN_EVENT"
    assert body["results"][2]["status"] == "FAILURE"
    assert "ITEM_NOT_IN_FORM" in body["results"][2]["message"]
    status, out, _ = cli.vql(f"SELECT item, value FROM item WHERE subject = '{SUBJ1}' AND form = 'DM'")
    assert out["responseDetails"]["total"] == 7  # the failed update wrote nothing

    # VQL readback: fields, CONTAINS, unit values, POST, PAGESIZE and cursor pagination
    status, out, _ = cli.vql(
        f"SELECT site, subject, event, form, item, value, unit FROM item "
        f"WHERE subject = '{SUBJ1}' AND form = 'VS' ORDER BY item PAGESIZE 100")
    assert status == 200
    by_item = {r["item"]: r for r in out["data"]}
    assert by_item["VSORRES_WEIGHT"]["value"] == "80.0"
    assert by_item["VSORRES_WEIGHT"]["unit"] == "KG"
    assert by_item["VSORRES_SYSBP"]["unit"] == "MMHG"
    status, out, _ = cli.vql(
        f"SELECT item FROM item WHERE subject = '{SUBJ1}' AND form CONTAINS ('DM', 'VS') "
        f"AND event = 'SCR' ORDER BY item")
    assert status == 200 and {r["item"] for r in out["data"]} >= {"SEX", "RFICDAT"}

    status, out, _ = cli.vql(f"SELECT item, value FROM item WHERE subject = '{SUBJ1}' ORDER BY item", method="POST")
    assert status == 200 and out["responseDetails"]["total"] > 10
    assert len(out["data"]) <= 1000

    status, out, _ = cli.vql(f"SELECT item FROM item WHERE subject = '{SUBJ1}' ORDER BY item PAGESIZE 0")
    assert status == 200 and out["data"] == [] and out["responseDetails"]["total"] > 0
    total = out["responseDetails"]["total"]

    status, page1, _ = cli.vql(
        f"SELECT item FROM item WHERE subject = '{SUBJ1}' ORDER BY item PAGESIZE 4")
    assert status == 200 and len(page1["data"]) == 4 and "next_page" in page1
    assert page1["next_page"] and page1["page_url"].startswith("/api/26.1/query?next_page=")
    seen = [r["item"] for r in page1["data"]]
    token = page1["next_page"]
    guard = 0
    while token:
        guard += 1
        assert guard < 100
        # the cursor is passed as a query parameter, without repeating q
        status, page, _ = cli.request(
            "GET", "/api/26.1/query?" + urlencode({"next_page": token}))
        assert status == 200
        seen.extend(r["item"] for r in page["data"])
        token = page.get("next_page")
    assert len(seen) == total and len(set(seen)) == total

    status, out, _ = cli.vql(f"SELECT item FROM item WHERE subject = '{SUBJ1}' ORDER BY item PAGESIZE 5",
                             pagesize_header=True)
    assert status == 200 and out["responseDetails"]["describeQuery"]["object"] == "item"
    assert "item" in out["responseDetails"]["describeQuery"]["fields"]


def test_submit_form_runs_rules_and_system_query(cli):
    cli.request("POST", "/api/26.1/clinicaldata/subjects", body={"site": SITE, "subjects": [SUBJ2]})
    form = {"site": SITE, "subject": SUBJ2, "event_group": "SCR", "event_group_seq": 1, "event": "SCR",
            "form": "VS", "form_seq": 1, "externally_owned": True,
            "items": _vs_items(sysbp="80", diabp="100")}
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/forms/data", body={"forms": [form]})
    assert status == 200 and body["results"][0]["status"] == "SUCCESS:CREATED"
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/forms/submit",
                                  body={k: form[k] for k in ("site", "subject", "event_group", "event_group_seq",
                                                             "event", "form", "form_seq")})
    assert status == 200 and body["results"][0]["status"] == "SUCCESS:UPDATED"
    effects = body["rule_effects"]
    assert effects.get("R02") == 1 and effects.get("R03") == 1
    status, out, _ = cli.vql(
        f"SELECT item, value FROM item WHERE subject = '{SUBJ2}' AND form = 'VS' AND item = 'VSORRES_BMI'")
    assert out["data"] == [{"item": "VSORRES_BMI", "value": "26.1"}]
    status, out, _ = cli.vql(f"SELECT status FROM form WHERE subject = '{SUBJ2}' AND form = 'VS'")
    assert out["data"] == [{"status": "submitted"}]
    # the rule effects and the system query are in the vaultsim tables
    con = sqlite3.connect(cli.srv.db_path)
    try:
        assert con.execute("SELECT written_by FROM item WHERE subject=? AND item='VSORRES_BMI'",
                           (SUBJ2,)).fetchone()[0] == "rule:R02"
        row = con.execute("SELECT query_id, origin, rule_id, status FROM query WHERE subject=? AND origin='system'",
                          (SUBJ2,)).fetchone()
        assert row is not None and row[1] == "system" and row[2] == "R03" and row[3] == "open"
        assert row[0].startswith("SYS-")
    finally:
        con.close()
    # submitting a form that does not exist returns a FAILURE result
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/forms/submit",
                                  body={"site": SITE, "subject": "NO-SUCH", "event_group": "SCR",
                                        "event_group_seq": 1, "event": "SCR", "form": "DM", "form_seq": 1})
    assert status == 200 and body["results"][0]["status"] == "FAILURE"
    assert body["results"][0]["message"] == "FORM_NOT_FOUND"


def test_did_not_occur_blocks_dates_and_forms(cli):
    cli.request("POST", "/api/26.1/clinicaldata/subjects", body={"site": SITE, "subjects": [SUBJ2]})
    dno = {"site": SITE, "subject": SUBJ2, "event_group": "LOGS", "event_group_seq": 1, "event": "LOGS"}
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/events/did-not-occur", body={"events": [dno]})
    assert status == 200 and body["results"][0]["status"] == "SUCCESS:CREATED"
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/events/did-not-occur", body={"events": [dno]})
    assert body["results"][0]["status"] == "SUCCESS:UPDATED"
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/forms/data", body={"forms": [{
        "site": SITE, "subject": SUBJ2, "event_group": "LOGS", "event_group_seq": 1, "event": "LOGS",
        "form": "AE", "form_seq": 1, "items": {"AETERM": {"value": "Headache"}}}]})
    assert body["results"][0]["status"] == "FAILURE"
    assert body["results"][0]["message"] == "EVENT_DID_NOT_OCCUR"
    status, body, _ = cli.request("POST", "/api/26.1/clinicaldata/events/dates", body={"events": [{
        "site": SITE, "subject": SUBJ2, "event_group": "LOGS", "event_group_seq": 1, "event": "LOGS",
        "date": "2024-05-01"}]})
    assert "FAILURE" in body["results"][0]["status"]


def test_vobjects_bulk_results_order_headers_and_duplicates(cli):
    headers = {"X-VaultAPI-ClientID": "crucible-migration-client-0.1.0", "X-VaultAPI-MigrationMode": "true"}
    data = {"records": [
        {"idParam": "cr1-a", "name__v": "Site A", "external_id__v": "CR1-A"},
        {"idParam": "cr1-b", "name__v": "Site B", "external_id__v": "CR1-B"},
    ]}
    status, body, resp_headers = cli.request("POST", "/api/26.1/vobjects/site__v", body=data, headers=headers)
    assert status == 200 and body["responseStatus"] == "SUCCESS"
    results = body["data"]["results"]
    assert [r["id_param_value"] for r in results] == ["cr1-a", "cr1-b"]
    assert [(r["status"], r["event"]) for r in results] == [
        ("SUCCESS", "created__sys"), ("SUCCESS", "created__sys")]
    assert all(r["errors"] == [] for r in results)
    assert _h(resp_headers, "X-VaultAPI-BurstLimitRemaining") is not None
    assert _h(resp_headers, "X-VaultAPI-ResponseDelay") == "0"

    # unchanged record -> WARNING (LOADED_UNCHANGED), changed -> updated__sys, new -> created__sys
    data2 = {"records": [
        {"idParam": "cr1-a", "name__v": "Site A", "external_id__v": "CR1-A"},
        {"idParam": "cr1-b", "name__v": "Site B changed", "external_id__v": "CR1-B"},
        {"idParam": "cr1-c", "name__v": "Site C", "external_id__v": "CR1-C"},
    ]}
    status, body2, _ = cli.request("POST", "/api/26.1/vobjects/site__v", body=data2, headers=headers)
    assert status == 200
    assert [(r["id_param_value"], r["status"], r["event"]) for r in body2["data"]["results"]] == [
        ("cr1-a", "WARNING", "updated__sys"),
        ("cr1-b", "SUCCESS", "updated__sys"),
        ("cr1-c", "SUCCESS", "created__sys"),
    ]

    # a duplicate idParam fails the whole batch and writes nothing
    dup = {"records": [
        {"idParam": "cr1-d", "name__v": "D1"},
        {"idParam": "cr1-d", "name__v": "D2"},
    ]}
    status, err, _ = cli.request("POST", "/api/26.1/vobjects/site__v", body=dup, headers=headers)
    assert status == 400 and err["errors"][0]["type"] == "DUPLICATE_ID_PARAM"
    status, listing, _ = cli.request("GET", "/api/26.1/vobjects/site__v")
    assert status == 200
    ids = [r["id"] for r in listing["data"]]
    assert "cr1-d" not in ids and ids == ["cr1-a", "cr1-b", "cr1-c"]
    changed = next(r for r in listing["data"] if r["id"] == "cr1-b")
    assert changed["name__v"] == "Site B changed"

    # VQL readback over the /vobjects object: idParam / unique field CONTAINS
    status, out, _ = cli.vql(
        "SELECT id, name__v, external_id__v FROM site__v WHERE id CONTAINS ('cr1-a', 'cr1-c') ORDER BY id")
    assert status == 200
    assert [r["id"] for r in out["data"]] == ["cr1-a", "cr1-c"]
    assert out["data"][0]["name__v"] == "Site A"
    status, out, _ = cli.vql(
        "SELECT id, name__v FROM site__v WHERE external_id__v CONTAINS ('CR1-B')")
    assert status == 200 and out["data"] == [{"id": "cr1-b", "name__v": "Site B changed"}]


def test_limits_errors_and_lazy_vobject_table(cli, vault_copy):
    # no vobject_record table until the first /vobjects write
    con = sqlite3.connect(vault_copy)
    try:
        assert con.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='vobject_record'").fetchone() \
               is None
    finally:
        con.close()

    huge_subjects = [f"S{i}" for i in range(101)]
    status, err, _ = cli.request("POST", "/api/26.1/clinicaldata/subjects",
                                 body={"site": SITE, "subjects": huge_subjects})
    assert status == 400 and err["responseStatus"] == "FAILURE"
    status, err, _ = cli.request("POST", "/api/26.1/clinicaldata/events/dates",
                                 body={"events": [{} for _ in range(101)]})
    assert status == 400
    status, err, _ = cli.request("POST", "/api/26.1/clinicaldata/forms/data",
                                 body={"forms": [{} for _ in range(26)]})
    assert status == 400
    status, err, _ = cli.request("POST", "/api/26.1/clinicaldata/forms/data", body={"forms": [{
        "site": SITE, "subject": SUBJ1, "event_group": "SCR", "event_group_seq": 1, "event": "SCR",
        "form": "DM", "form_seq": 1,
        "items": {f"I{i}": {"value": "x"} for i in range(101)}}]})
    assert status == 400

    status, err, _ = cli.request("POST", "/api/26.1/clinicaldata/subjects", body=None,
                                 headers={"Content-Type": "application/json"})
    assert status == 400 and err["errors"][0]["type"] == "INVALID_BODY"
    status, err, _ = cli.request("POST", "/api/26.1/clinicaldata/subjects", body=None,
                                 headers={"Content-Type": "application/json"}, auth=False)
    assert status == 401
    # malformed JSON through the raw request helper
    req = Request(cli.srv.base_url + "/api/26.1/clinicaldata/subjects", data=b"{not json",
                  headers={"Content-Type": "application/json", "Authorization": cli.sid}, method="POST")
    try:
        urlopen(req, timeout=10)
        raise AssertionError("expected HTTPError")
    except HTTPError as e:
        assert e.code == 400 and json.loads(e.read())["errors"][0]["type"] == "INVALID_JSON"

    status, err, _ = cli.request("GET", "/api/26.1/clinicaldata/subjects")
    assert status == 405
    status, err, _ = cli.request("GET", "/api/26.1/unknown")
    assert status == 404
    status, err, _ = cli.request("GET", "/api/99.9/query?q=SELECT+*+FROM+item")
    assert status == 404 and err["errors"][0]["type"] == "UNSUPPORTED_VERSION"
    status, err, _ = cli.request("GET", "/api/26.1/query?q=" + "x" * 6001)
    assert status == 400 and err["errors"][0]["type"] == "QUERY_TOO_LONG"
    status, err, _ = cli.request("GET", "/api/26.1/query?" + urlencode({"q": "SELECT * FROM item WHERE form IN ('DM')"}))
    assert status == 400 and err["errors"][0]["type"] == "INVALID_QUERY"
    status, err, _ = cli.request("GET", "/api/26.1/query?" + urlencode({"q": "SELECT * FROM nope"}))
    # unknown objects are empty vobjects until written, not an error
    assert status == 200 and err["data"] == []

    status, err, _ = cli.request("POST", "/api/26.1/vobjects/site__v",
                                 body={"records": [{"idParam": f"r{i}"} for i in range(501)]})
    assert status == 400 and err["errors"][0]["type"] == "INVALID_BODY"
    status, err, _ = cli.request("GET", "/api/26.1/clinicaldata/jobs/JOB-999999")
    assert status == 404 and err["errors"][0]["type"] == "JOB_NOT_FOUND"
    status, err, _ = cli.request("POST", "/api/26.1/query", body={"q": "SELECT * FROM item"}, auth=False)
    assert status == 401

    # a clinical-only server use left the table absent; the first /vobjects call creates it
    status, body, _ = cli.request("POST", "/api/26.1/vobjects/site__v",
                                  body={"records": [{"idParam": "cr1-a", "name__v": "A"}]})
    assert status == 200
    con = sqlite3.connect(vault_copy)
    try:
        assert con.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='vobject_record'").fetchone()
        audit = con.execute("SELECT COUNT(*) FROM vault_audit WHERE object_level='vobject'").fetchone()[0]
        assert audit == 1
    finally:
        con.close()


def test_cli_serve_command_starts_on_loopback(vault_copy, capsys):
    """``vaultsim serve`` refuses a non-loopback host and describes itself on the root path."""
    from vaultsim.cli import main as vaultsim_main

    assert vaultsim_main(["serve", str(vault_copy), "--host", "0.0.0.0", "--port", "0"]) == 2
    statuses = {"calls": 0}

    # start the command in a background thread and stop it by closing the server via its own port
    import threading
    import time

    def run():
        vaultsim_main(["serve", str(vault_copy), "--host", "127.0.0.1", "--port", "0",
                       "--user", USER, "--password", PASSWORD, "--vault-id", "cli-vault"])

    # port 0: the CLI prints the chosen URL; read it, call the root, then exit is not trivial to
    # signal, so use the in-process server class for the request check and the CLI only for refusal
    t = threading.Thread(target=run, daemon=True)
    t.start()
    out = ""
    for _ in range(100):
        out = capsys.readouterr().out
        if '"url"' in out:
            break
        time.sleep(0.05)
    assert '"url"' in out
    info = json.loads(out)
    assert info["url"].startswith("http://127.0.0.1:")
    # the daemon thread dies with the test; request the root description
    with urlopen(info["url"] + "/", timeout=5) as r:
        root = json.loads(r.read().decode("utf-8"))
    assert root["responseStatus"] == "SUCCESS" and root["apiVersion"] == "26.1"
    assert "sources" in root and "clinical_data_api" in root["sources"]
    statuses["calls"] += 1
    assert statuses["calls"] == 1
