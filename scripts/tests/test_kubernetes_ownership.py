"""Offline classification; never read credentials or create native resources."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
from check_kubernetes_ownership import evaluate, unique_members


class OwnershipInventoryTests(unittest.TestCase):
    def pair(self, kind="Pod", domain="chapchoo.io"):
        shared = {"kind": kind, "namespace": "fixture", "name": "original"}
        witness = {"computer": "c", "provider": "p", "execution": "e"}
        if kind == "PersistentVolumeClaim":
            witness["execution"] = None
        record = {**shared, **witness, "uid": "original-uid"}
        metadata = {
            **shared,
            "status": 200,
            "uid": "original-uid",
            "deletionTimestamp": None,
            "hasOwnerReferences": False,
            "annotations": {
                f"{domain}/{k}": v for k, v in witness.items() if v is not None
            },
        }
        return record, metadata

    def test_only_exact_originals_are_conversion_candidates(self):
        for kind in ("Pod", "PersistentVolumeClaim", "Secret"):
            record, old = self.pair(kind)
            _, current = self.pair(kind, "chapchoo.com")
            for obs, expected in [
                (old, "needs-conversion"),
                (current, "canonical"),
                ({**old, "uid": "replacement"}, "different-uid"),
                ({**old, "hasOwnerReferences": True}, "deleting-or-controlled"),
                ({**old, "deletionTimestamp": "now"}, "deleting-or-controlled"),
                (
                    {
                        "kind": kind,
                        "namespace": "fixture",
                        "name": "original",
                        "status": 403,
                    },
                    "unobserved",
                ),
                (
                    {
                        "kind": kind,
                        "namespace": "fixture",
                        "name": "original",
                        "status": 404,
                    },
                    "observed-absent",
                ),
            ]:
                with self.subTest(kind=kind, expected=expected):
                    self.assertEqual(evaluate([record], [obs])[0]["result"], expected)

    def test_conflicting_or_partial_markers_are_never_proof(self):
        record, old = self.pair("PersistentVolumeClaim")
        for key, value in [
            ("chapchoo.io/execution", "e"),
            ("chapchoo.com/computer", "c"),
            ("chapchoo.io/provider", "other"),
        ]:
            obs = {**old, "annotations": {**old["annotations"], key: value}}
            self.assertEqual(
                evaluate([record], [obs])[0]["result"],
                "conflicting-or-incomplete-markers",
            )

    def test_incomplete_exports_are_not_matched_by_name(self):
        record, old = self.pair()
        for bad in ["", " ", "a/b", "a" * 129]:
            self.assertEqual(
                evaluate([{**record, "computer": bad}], [old])[0]["result"],
                "incomplete-witness",
            )
        self.assertEqual(evaluate([record], [])[0]["result"], "unobserved")
        self.assertEqual(
            evaluate([{**record, "uid": None}], [old])[0]["result"],
            "incomplete-witness",
        )
        with self.assertRaises(ValueError):
            evaluate([record], [{**old, "namespace": "different"}])
        with self.assertRaises(ValueError):
            evaluate([record, record], [old])

    def test_empty_or_invalid_export_never_returns_success(self):
        with tempfile.TemporaryDirectory() as directory:
            file = Path(directory) / "export.json"
            command = [
                sys.executable,
                str(SCRIPTS / "check_kubernetes_ownership.py"),
                str(file),
                str(file),
            ]
            for body, code in [("[]", 1), ("not json", 2)]:
                file.write_text(body, encoding="utf-8")
                self.assertEqual(
                    subprocess.run(
                        command, capture_output=True, check=False
                    ).returncode,
                    code,
                )

    def test_malformed_metadata_or_duplicate_addresses_cannot_pass(self):
        rec, obs = self.pair(domain="chapchoo.com")
        for change in [
            {"data": {}},
            {"hasOwnerReferences": 0},
            {"status": 200.0},
            {"annotations": {**obs["annotations"], "fixture/other": {}}},
            {"uid": "bad uid"},
            {"uid": "é" * 513},
        ]:
            with (
                self.subTest(change=change),
                self.assertRaises((TypeError, ValueError)),
            ):
                evaluate([rec], [{**obs, **change}])
        for change in [{"name": "bad/name"}, {"namespace": "a" * 64}, {"name": "bad-"}]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                evaluate([{**rec, **change}], [{**obs, **change}])
        with self.assertRaises(ValueError):
            evaluate([rec, {**rec, "name": "second"}], [obs])
        with self.assertRaises(ValueError):
            evaluate(
                [rec, {**rec, "name": "second", "uid": "other"}],
                [obs, {**obs, "name": "second"}],
            )

    def test_raw_duplicate_members_are_rejected_at_any_depth(self):
        for raw in [
            '[{"uid":"wrong","uid":"original"}]',
            '[{"annotations":{"chapchoo.com/provider":"wrong","chapchoo.com/provider":"expected"}}]',
        ]:
            with self.assertRaises(ValueError):
                json.loads(raw, object_pairs_hook=unique_members)


if __name__ == "__main__":
    unittest.main()
