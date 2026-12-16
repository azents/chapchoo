"""Compare exported allocation witnesses and metadata; never contact a cluster."""

import argparse
import json
import re
import sys
import unicodedata
from pathlib import Path

ADDRESS = {"kind", "namespace", "name"}
MARKERS = {
    f"{domain}/{field}"
    for domain in ("chapchoo.com", "chapchoo.io")
    for field in ("provider", "computer", "execution")
}


def unique_members(pairs):
    result = {}
    for name, value in pairs:
        if name in result:
            raise ValueError("duplicate JSON member")
        result[name] = value
    return result


def valid_name(value, limit):
    return (
        isinstance(value, str)
        and len(value) <= limit
        and re.fullmatch(r"[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?", value)
    )


def valid_uid(value):
    return (
        isinstance(value, str)
        and 0 < len(value.encode("utf-8")) <= 1024
        and not any(c.isspace() or unicodedata.category(c) == "Cc" for c in value)
    )


def key(row):
    value = tuple(row[field] for field in ("kind", "namespace", "name"))
    if (
        value[0] not in ("Pod", "PersistentVolumeClaim", "Secret")
        or not valid_name(value[1], 63)
        or not valid_name(value[2], 253)
    ):
        raise ValueError("invalid resource key")
    return value


def validate_observation(row):
    code = row["status"]
    if type(code) is not int or not 100 <= code <= 599:
        raise ValueError("invalid HTTP status")
    fields = ADDRESS | {"status"}
    if code == 200:
        fields |= {"uid", "annotations", "deletionTimestamp", "hasOwnerReferences"}
        if not valid_uid(row["uid"]):
            raise ValueError("invalid observed UID")
        if type(row["hasOwnerReferences"]) is not bool:
            raise TypeError("expected owner-reference presence")
        if row["deletionTimestamp"] is not None and not isinstance(
            row["deletionTimestamp"], str
        ):
            raise TypeError("invalid deletion timestamp")
        annotations = row["annotations"]
        if not isinstance(annotations, dict):
            raise TypeError("invalid ownership metadata")
        if annotations.keys() - MARKERS or not all(
            isinstance(v, str) for v in annotations.values()
        ):
            raise ValueError("unexpected annotation")
    if row.keys() != fields:
        raise ValueError("unexpected observation fields")


def indexed(rows, *, observations, uid_addresses):
    if not isinstance(rows, list):
        raise TypeError("expected an inventory array")
    result = {}
    for row in rows:
        if not isinstance(row, dict):
            raise TypeError("expected inventory row")
        k = key(row)
        if observations:
            validate_observation(row)
        elif row.keys() != ADDRESS | {"uid", "computer", "provider", "execution"}:
            raise ValueError("unexpected allocation fields")
        uid = row.get("uid")
        if valid_uid(uid) and uid_addresses.setdefault(uid, k) != k:
            raise ValueError("UID reused across native addresses")
        if k in result:
            raise ValueError("duplicate resource key")
        result[k] = row
    return result


def classify(record, observation):
    kind = record["kind"]
    execution = record["execution"]
    witness = {"computer": record["computer"], "provider": record["provider"]}
    if kind != "PersistentVolumeClaim":
        witness["execution"] = execution
    if (
        not valid_uid(record["uid"])
        or not all(
            isinstance(v, str) and re.fullmatch(r"[a-zA-Z0-9_.:-]{1,128}", v)
            for v in witness.values()
        )
        or (kind == "PersistentVolumeClaim" and execution is not None)
    ):
        return "incomplete-witness"
    if observation is None or observation["status"] != 200:
        if observation is not None and observation["status"] == 404:
            return "observed-absent"
        return "unobserved"
    if observation["uid"] != record["uid"]:
        return "different-uid"
    if (
        observation["deletionTimestamp"] is not None
        or observation["hasOwnerReferences"]
    ):
        return "deleting-or-controlled"
    annotations = observation["annotations"]
    prefixes = ("chapchoo.com/", "chapchoo.io/")
    actual = [
        {
            k: annotations[p + k]
            for k in ("provider", "computer", "execution")
            if p + k in annotations
        }
        for p in prefixes
    ]
    current, previous = actual
    if any(values and values != witness for values in actual):
        return "conflicting-or-incomplete-markers"
    if current == witness:
        return "canonical"
    if previous == witness:
        return "needs-conversion"
    return "missing-markers"


def evaluate(records, observations):
    uid_addresses = {}
    expected = indexed(records, observations=False, uid_addresses=uid_addresses)
    actual = indexed(observations, observations=True, uid_addresses=uid_addresses)
    if actual.keys() - expected.keys():
        raise ValueError("observation without a matching allocation")
    return [
        {
            "kind": k[0],
            "namespace": k[1],
            "name": k[2],
            "result": classify(expected[k], actual.get(k)),
        }
        for k in sorted(expected)
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("allocations", type=Path)
    parser.add_argument("observations", type=Path)
    args = parser.parse_args()
    try:
        rows = evaluate(
            json.loads(
                args.allocations.read_text(encoding="utf-8"),
                object_pairs_hook=unique_members,
            ),
            json.loads(
                args.observations.read_text(encoding="utf-8"),
                object_pairs_hook=unique_members,
            ),
        )
    except (OSError, ValueError, KeyError, TypeError):
        print("Invalid inventory or metadata export; no assessment.", file=sys.stderr)
        return 2
    print(json.dumps(rows, indent=2))
    # A missing resource needs a separate lifecycle disposition, never adoption.
    # An empty or truncated export cannot prove an installation is ready.
    return 0 if rows and all(row["result"] == "canonical" for row in rows) else 1


if __name__ == "__main__":
    sys.exit(main())
