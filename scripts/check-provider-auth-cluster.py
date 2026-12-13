#!/usr/bin/env python3
"""Own one disposable kind cluster for real chart/TokenReview/Computer acceptance."""

from __future__ import annotations

import argparse
import base64
import json
import os
import secrets
import socket
import subprocess
import tempfile
import time
from builtins import BaseExceptionGroup
from contextlib import ExitStack, contextmanager
from pathlib import Path

from provider_attachment_fixture import provision

ROOT = Path(__file__).resolve().parents[1]


def run(arguments: list[str], *, stdin: str | None = None) -> str:
    result = subprocess.run(
        arguments, input=stdin, text=True, capture_output=True, check=False
    )
    if result.returncode:
        # Kubernetes input/output can contain synthetic credentials. Never echo it.
        if arguments[0] == "node":
            for line in result.stdout.splitlines():
                if line.startswith("Provider acceptance:"):
                    print(line)
        raise RuntimeError(f"Disposable acceptance command failed: {arguments[0]}")
    return result.stdout


@contextmanager
def forward_service(kubectl, namespace, service):
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    child = subprocess.Popen(
        kubectl + ["-n", namespace, "port-forward", service, f"{port}:50051"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        deadline = time.monotonic() + 15
        while child.poll() is None and time.monotonic() < deadline:
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=0.5):
                    break
            except OSError:
                time.sleep(0.1)
        else:
            raise RuntimeError("Owned port forward was not ready")
        yield f"127.0.0.1:{port}"
    finally:
        child.terminate()
        try:
            child.wait(timeout=10)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=5)


def split_fixture_cutover(kubectl, namespace):
    """Only the empty test installation changes deployment input ownership."""
    local = kubectl + ["-n", namespace]
    deadline = time.monotonic() + 40
    while time.monotonic() < deadline:
        result = run(
            local
            + [
                "exec",
                "deployment/postgres",
                "--",
                "psql",
                "-XAt",
                "-U",
                "fixture",
                "-d",
                "chapchoo",
                "-c",
                "SELECT count(*) FROM chat_attachment_blob_binding WHERE location_digest IS NOT NULL",
            ]
        )
        if result.strip() == "1":
            break
        time.sleep(0.5)
    else:
        raise RuntimeError("Split fixture automatic first connection did not bind")
    admission = "CHAPCHOO_ATTACHMENT_ADMISSION-"
    # Credentials remain explicitly deployment-owned on both consumers.
    # Remove only the fixture admission override before the measured test.
    deployments = [
        f"deployment/acceptance-backend-{role}"
        for role in ("client", "control", "admin")
    ]
    run(local + ["set", "env", *deployments, admission])
    for deployment in deployments:
        run(local + ["rollout", "status", deployment, "--timeout=120s"])
    return fixture_processes(local)


def fixture_processes(kubectl):
    response = json.loads(run(kubectl + ["get", "pods", "-o", "json"]))
    current = sorted(
        (
            pod["metadata"]["uid"],
            tuple(
                state.get("restartCount", 0)
                for state in pod["status"].get("containerStatuses", [])
            ),
        )
        for pod in response["items"]
        if pod["metadata"]["name"].startswith(
            (
                "acceptance-backend-client-",
                "acceptance-backend-control-",
                "acceptance-backend-admin-",
            )
        )
        and not pod["metadata"].get("deletionTimestamp")
    )
    if len(current) != 3:
        raise RuntimeError("Expected one running Pod for each split fixture role")
    return current


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--image", required=True, help="Existing current-run Docker image"
    )
    parser.add_argument(
        "--verify-saved-mount",
        action="store_true",
        help="Use a disposable ext4-backed local-path root and verify product mount pairing",
    )
    parser.add_argument(
        "--attachment-policy",
        type=Path,
        help="Exact scoped policy for the disposable RustFS journey",
    )
    parser.add_argument(
        "--rustfs-cli",
        type=Path,
        help="Path to a verified RustFS rc binary for the disposable journey",
    )
    parser.add_argument(
        "--verify-split-settings",
        action="store_true",
        help="Verify live Admin admission on separate Client and Control workloads",
    )
    options = parser.parse_args()
    if options.verify_split_settings and not options.attachment_policy:
        parser.error("Split settings verification requires the attachment journey")
    if bool(options.attachment_policy) != bool(options.rustfs_cli):
        parser.error("The attachment journey requires both a policy and RustFS CLI")
    if options.attachment_policy and not options.verify_saved_mount:
        parser.error("The attachment journey requires --verify-saved-mount")
    cluster = "provider-auth-" + secrets.token_hex(4)
    with tempfile.TemporaryDirectory(prefix="chapchoo-provider-auth-") as folder:
        private = Path(folder)
        os.chmod(private, 0o700)
        kubeconfig = private / "config"
        created = False
        saved: Path | None = None
        trusted_image: str | None = None
        forwards = ExitStack()
        primary: BaseException | None = None
        try:
            kind_config = []
            if options.verify_saved_mount:
                saved = private / "saved-volumes"
                saved.mkdir()
                if (
                    run(["findmnt", "-n", "-o", "FSTYPE", "-T", str(saved)]).strip()
                    != "ext4"
                ):
                    raise ValueError(
                        "Saved mount acceptance requires a local ext4 fixture root"
                    )
                config = private / "kind.json"
                config.write_text(
                    json.dumps(
                        {
                            "kind": "Cluster",
                            "apiVersion": "kind.x-k8s.io/v1alpha4",
                            "nodes": [
                                {
                                    "role": "control-plane",
                                    "extraMounts": [
                                        {
                                            "hostPath": str(saved),
                                            "containerPath": "/var/local-path-provisioner",
                                        }
                                    ],
                                }
                            ],
                        }
                    )
                )
                kind_config = ["--config", str(config)]
            # Record attempted ownership before creating: partial startup still needs cleanup.
            created = True
            run(
                [
                    "kind",
                    "create",
                    "cluster",
                    "--name",
                    cluster,
                    "--image",
                    "kindest/node:v1.35.0",
                    "--kubeconfig",
                    str(kubeconfig),
                    "--wait",
                    "120s",
                    *kind_config,
                ]
            )
            print(f"Disposable kind cluster ready: {cluster}")
            os.chmod(kubeconfig, 0o600)
            run(["kind", "load", "docker-image", options.image, "--name", cluster])
            kubectl = ["kubectl", "--kubeconfig", str(kubeconfig)]
            namespace = "provider-acceptance"
            password = secrets.token_urlsafe(32)
            resources = [
                {
                    "apiVersion": "v1",
                    "kind": "Namespace",
                    "metadata": {"name": namespace},
                },
                {
                    "apiVersion": "v1",
                    "kind": "Secret",
                    "metadata": {"name": "backend", "namespace": namespace},
                    "stringData": {
                        "secret-key": base64.urlsafe_b64encode(
                            secrets.token_bytes(32)
                        ).decode(),
                        "password": password,
                        "postgres-url": f"postgresql://fixture:{password}@postgres.{namespace}.svc:5432/chapchoo",
                    },
                },
                {
                    "apiVersion": "v1",
                    "kind": "Service",
                    "metadata": {"name": "postgres", "namespace": namespace},
                    "spec": {
                        "selector": {"app": "postgres"},
                        "ports": [{"port": 5432}],
                    },
                },
                {
                    "apiVersion": "apps/v1",
                    "kind": "Deployment",
                    "metadata": {"name": "postgres", "namespace": namespace},
                    "spec": {
                        "selector": {"matchLabels": {"app": "postgres"}},
                        "template": {
                            "metadata": {"labels": {"app": "postgres"}},
                            "spec": {
                                "automountServiceAccountToken": False,
                                "containers": [
                                    {
                                        "name": "postgres",
                                        "image": "postgres:18-alpine",
                                        "env": [
                                            {
                                                "name": "POSTGRES_USER",
                                                "value": "fixture",
                                            },
                                            {
                                                "name": "POSTGRES_DB",
                                                "value": "chapchoo",
                                            },
                                            {
                                                "name": "POSTGRES_PASSWORD",
                                                "valueFrom": {
                                                    "secretKeyRef": {
                                                        "name": "backend",
                                                        "key": "password",
                                                    }
                                                },
                                            },
                                        ],
                                        "readinessProbe": {
                                            "exec": {
                                                "command": [
                                                    "pg_isready",
                                                    "-U",
                                                    "fixture",
                                                    "-d",
                                                    "chapchoo",
                                                ]
                                            },
                                            "periodSeconds": 2,
                                        },
                                    }
                                ],
                            },
                        },
                    },
                },
            ]
            if options.verify_split_settings:
                redis_password = secrets.token_hex(32)
                resources[1]["stringData"].update(
                    {
                        "redis-password": redis_password,
                        "redis-url": f"redis://:{redis_password}@postgres.{namespace}.svc:6379/",
                    }
                )
                ports = resources[2]["spec"]["ports"]
                ports[0]["name"] = "postgres"
                ports.append({"name": "changes", "port": 6379})
                resources[3]["spec"]["template"]["spec"]["containers"].append(
                    {
                        "name": "changes",
                        "image": "redis:8-alpine@sha256:7c001f908c1ff6b7cb87fabf75dce17abea4de0f4a4a1e26d94a43a7c2a4ddb2",
                        "args": [
                            "redis-server",
                            "--save",
                            "",
                            "--appendonly",
                            "no",
                            "--requirepass",
                            "$(PASSWORD)",
                        ],
                        "env": [
                            {
                                "name": "PASSWORD",
                                "valueFrom": {
                                    "secretKeyRef": {
                                        "name": "backend",
                                        "key": "redis-password",
                                    }
                                },
                            }
                        ],
                        "readinessProbe": {
                            "tcpSocket": {"port": 6379},
                            "periodSeconds": 2,
                        },
                    }
                )
            run(
                kubectl + ["apply", "-f", "-"],
                stdin=json.dumps(
                    {"apiVersion": "v1", "kind": "List", "items": resources}
                ),
            )
            run(
                kubectl
                + [
                    "-n",
                    namespace,
                    "rollout",
                    "status",
                    "deployment/postgres",
                    "--timeout=120s",
                ]
            )
            image = options.image
            attachment_values = None
            if options.attachment_policy:
                trusted_image = f"chapchoo-kube-storage-fixture:{cluster}"
                attachment_values = provision(
                    kubectl,
                    cluster,
                    namespace,
                    private,
                    image,
                    trusted_image,
                    options.rustfs_cli.resolve(strict=True),
                    options.attachment_policy.resolve(strict=True),
                )
                image = trusted_image
                print("Disposable TLS RustFS and scoped consumer are ready")
            repository, separator, tag = image.rpartition(":")
            if not separator or not repository or not tag:
                raise ValueError("Acceptance image requires an explicit tag")
            values = {
                "prerequisitesConfirmed": True,
                "fullnameOverride": "acceptance",
                "database": {"existingSecret": "backend"},
                "secretKey": {"existingSecret": "backend"},
                "backend": {
                    "image": {
                        "repository": repository,
                        "tag": tag,
                        "pullPolicy": "Never",
                    }
                },
                "general": {
                    "enabled": False,
                    "publicUrl": "https://acceptance.example.invalid",
                },
                "admin": {"enabled": False},
                "kubernetesProvider": {"enabled": True},
            }
            if attachment_values:
                if options.verify_split_settings:
                    values["backend"]["topology"] = "separate"
                    values["backend"]["changeRedisSecret"] = "backend"
                    attachment_values["admission"] = False
                values["chatAttachments"] = attachment_values
            path = private / "values.json"
            path.write_text(json.dumps(values))
            run(
                [
                    "helm",
                    "install",
                    "acceptance",
                    str(ROOT / "infra/charts/chapchoo"),
                    "--kubeconfig",
                    str(kubeconfig),
                    "--namespace",
                    namespace,
                    "--values",
                    str(path),
                    "--wait",
                    "--timeout",
                    "180s",
                ]
            )
            for name, args in [
                (
                    "setup",
                    [
                        "get",
                        "secret",
                        "acceptance-setup-proof",
                        "-o",
                        "jsonpath={.data.setup-proof}",
                    ],
                ),
                (
                    "sa",
                    [
                        "create",
                        "token",
                        "acceptance-provider",
                        "--audience=chapchoo-provider-auth",
                        "--duration=10m",
                    ],
                ),
                (
                    "wrong-audience",
                    [
                        "create",
                        "token",
                        "acceptance-provider",
                        "--audience=wrong-audience",
                        "--duration=10m",
                    ],
                ),
            ]:
                content = run(kubectl + ["-n", namespace] + args)
                if name == "setup":
                    content = base64.b64decode(content, validate=True).decode()
                target = private / name
                target.write_text(content)
                target.chmod(0o600)
            processes = (
                split_fixture_cutover(kubectl, namespace)
                if options.verify_split_settings
                else None
            )
            general = forwards.enter_context(
                forward_service(kubectl, namespace, "service/acceptance-general-grpc")
            )
            admin = (
                forwards.enter_context(
                    forward_service(
                        kubectl, namespace, "deployment/acceptance-backend-admin"
                    )
                )
                if processes
                else None
            )
            control = (
                forwards.enter_context(
                    forward_service(
                        kubectl, namespace, "deployment/acceptance-backend-control"
                    )
                )
                if processes
                else None
            )
            output = run(
                [
                    "node",
                    str(
                        ROOT
                        / "typescript/packages/rpc-client/test/provider-acceptance.mjs"
                    ),
                    general,
                    "acceptance-kubernetes",
                    str(private / "setup"),
                    str(private / "sa"),
                    str(private / "wrong-audience"),
                    str(kubeconfig),
                    "acceptance-computers",
                    *([namespace] if options.verify_saved_mount else []),
                    *(["attachments"] if attachment_values else []),
                    *([admin, control] if admin else []),
                ]
            )
            print(output.strip())
            if processes:
                if fixture_processes(kubectl + ["-n", namespace]) != processes:
                    raise RuntimeError(
                        "Admin, Client or Control restarted during the live settings test"
                    )
                print(
                    "Split fixture: Admin, Client and Control Pod identities and restart counts stayed unchanged"
                )
            print("Disposable SA/TokenReview chart acceptance passed")
        except (RuntimeError, ValueError, OSError, KeyboardInterrupt) as error:
            primary = error
        finally:
            forwards.close()
            if created:
                try:
                    run(["kind", "delete", "cluster", "--name", cluster])
                    if saved is not None:
                        # The node's PVC contents belong to the restricted
                        # Connector UID. Mount only this run's empty-on-entry
                        # scratch root, after the cluster has been removed.
                        run(
                            [
                                "docker",
                                "run",
                                "--rm",
                                "--pull",
                                "never",
                                "--network",
                                "none",
                                "--read-only",
                                "--user",
                                "0:0",
                                "--cap-drop=ALL",
                                "--cap-add=DAC_OVERRIDE",
                                "--security-opt=no-new-privileges",
                                "--mount",
                                f"type=bind,src={saved},dst=/owned-scratch",
                                "--entrypoint",
                                "/bin/sh",
                                options.image,
                                "-ec",
                                "find /owned-scratch -mindepth 1 -maxdepth 1 -exec rm -rf -- {} +",
                            ]
                        )
                    if (
                        trusted_image
                        and subprocess.run(
                            ["docker", "image", "inspect", trusted_image],
                            stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL,
                            check=False,
                        ).returncode
                        == 0
                    ):
                        run(["docker", "image", "rm", trusted_image])
                except (RuntimeError, OSError) as cleanup:
                    if primary is not None:
                        raise BaseExceptionGroup(
                            "Acceptance and owned cleanup failed", [primary, cleanup]
                        ) from None
                    raise
        if primary is not None:
            raise primary


if __name__ == "__main__":
    main()
