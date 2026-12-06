"""Test-only TLS RustFS and a scoped consumer in a disposable kind cluster."""

import json
import secrets
import socket
import ssl
import subprocess
import time
import urllib.error
import urllib.request

RUSTFS_IMAGE = "rustfs/rustfs@sha256:8cc9801755448b71a786705ce76692c77e14936cccd87cf2fc31842e58f4d1ff"


def checked(args, stage, *, data=None, env=None, cwd=None):
    try:
        result = subprocess.run(
            args,
            input=data,
            env=env,
            cwd=cwd,
            text=True,
            capture_output=True,
            timeout=125,
            check=False,
        )
    except subprocess.TimeoutExpired:
        raise RuntimeError(f"Attachment fixture timed out at {stage}") from None
    if result.returncode:
        raise RuntimeError(f"Attachment fixture failed at {stage}; output withheld")
    return result.stdout


def provision(
    kubectl, cluster, namespace, private, base_image, trusted_image, rc, policy
):
    """The caller owns the cluster, private directory and derived image."""
    endpoint = f"fixture-rustfs.{namespace}.svc.cluster.local"
    trust = private / "trust-image"
    trust.mkdir()
    ca = trust / "fixture-rustfs.crt"
    ca_key = private / "ca.key"
    key = private / "server.key"
    cert = private / "server.crt"
    csr = private / "server.csr"
    extensions = private / "server.ext"
    extensions.write_text(
        f"subjectAltName=DNS:{endpoint},IP:127.0.0.1\n"
        "extendedKeyUsage=serverAuth\n"
        "basicConstraints=critical,CA:FALSE\n"
        "keyUsage=critical,digitalSignature,keyEncipherment\n"
        "subjectKeyIdentifier=hash\nauthorityKeyIdentifier=keyid:always\n"
    )
    checked(
        [
            "openssl",
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=Disposable attachment fixture",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
            "-addext",
            "subjectKeyIdentifier=hash",
            "-keyout",
            str(ca_key),
            "-out",
            str(ca),
        ],
        "fixture CA",
    )
    checked(
        [
            "openssl",
            "req",
            "-new",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-subj",
            f"/CN={endpoint}",
            "-keyout",
            str(key),
            "-out",
            str(csr),
        ],
        "store TLS key",
    )
    checked(
        [
            "openssl",
            "x509",
            "-req",
            "-days",
            "1",
            "-in",
            str(csr),
            "-CA",
            str(ca),
            "-CAkey",
            str(ca_key),
            "-CAcreateserial",
            "-extfile",
            str(extensions),
            "-out",
            str(cert),
        ],
        "store certificate",
    )
    ca_key.unlink()
    # The CA, never a private key, is the only added file in the derived
    # private image. Kubernetes API authentication keeps its own trust.
    checked(
        ["docker", "build", "-f", "-", "-t", trusted_image, str(trust)],
        "fixture client trust image",
        data=f"""FROM {base_image}
USER root
COPY fixture-rustfs.crt /usr/local/share/ca-certificates/
RUN update-ca-certificates
USER 10001:10001
""",
    )
    checked(
        ["kind", "load", "docker-image", trusted_image, "--name", cluster],
        "loading the fixture trust image",
    )
    print("Attachment fixture: loaded a client image containing only the fixture CA")
    root_id, root_key = "fixture" + secrets.token_hex(8), secrets.token_hex(24)
    k = kubectl + ["-n", namespace]

    def apply(*resources):
        checked(
            k + ["apply", "-f", "-"],
            "store manifests",
            data=json.dumps(
                {
                    "apiVersion": "v1",
                    "kind": "List",
                    "items": resources,
                }
            ),
        )

    def resource(kind, name, **fields):
        return {"apiVersion": "v1", "kind": kind, "metadata": {"name": name}, **fields}

    label = {"app": "fixture-rustfs"}
    apply(
        resource(
            "Secret",
            "fixture-rustfs",
            stringData={
                "rustfs_cert.pem": cert.read_text(),
                "rustfs_key.pem": key.read_text(),
                "RUSTFS_ACCESS_KEY": root_id,
                "RUSTFS_SECRET_KEY": root_key,
            },
        ),
        resource(
            "Service",
            "fixture-rustfs",
            spec={"selector": label, "ports": [{"port": 9000}]},
        ),
        resource(
            "Pod",
            "fixture-rustfs",
            spec={
                "automountServiceAccountToken": False,
                "securityContext": {"fsGroup": 10001},
                "containers": [
                    {
                        "name": "store",
                        "image": RUSTFS_IMAGE,
                        "securityContext": {
                            "allowPrivilegeEscalation": False,
                            "capabilities": {"drop": ["ALL"]},
                        },
                        "env": [
                            {
                                "name": name,
                                "valueFrom": {
                                    "secretKeyRef": {
                                        "name": "fixture-rustfs",
                                        "key": name,
                                    }
                                },
                            }
                            for name in ("RUSTFS_ACCESS_KEY", "RUSTFS_SECRET_KEY")
                        ]
                        + [
                            {"name": "RUSTFS_TLS_PATH", "value": "/tls"},
                            {"name": "RUSTFS_CONSOLE_ENABLE", "value": "false"},
                        ],
                        "readinessProbe": {"tcpSocket": {"port": 9000}},
                        "volumeMounts": [
                            {"name": "data", "mountPath": "/data"},
                            {"name": "tls", "mountPath": "/tls", "readOnly": True},
                        ],
                    }
                ],
                "volumes": [
                    {"name": "data", "emptyDir": {}},
                    {
                        "name": "tls",
                        "secret": {
                            "secretName": "fixture-rustfs",
                            "items": [
                                {
                                    "key": f"rustfs_{part}.pem",
                                    "path": f"rustfs_{part}.pem",
                                }
                                for part in ("key", "cert")
                            ],
                        },
                    },
                ],
            },
        )
        | {"metadata": {"name": "fixture-rustfs", "labels": label}},
    )
    checked(
        k + ["wait", "--for=condition=Ready", "pod/fixture-rustfs", "--timeout=100s"],
        "RustFS readiness",
    )
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    with subprocess.Popen(
        k
        + ["port-forward", "--address=127.0.0.1", "pod/fixture-rustfs", f"{port}:9000"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    ) as forward:
        try:
            local = f"https://127.0.0.1:{port}"
            context = ssl.create_default_context(cafile=str(ca))
            opener = urllib.request.build_opener(
                urllib.request.ProxyHandler({}),
                urllib.request.HTTPSHandler(context=context),
            )
            deadline = time.monotonic() + 30
            reason = "port forward"
            while forward.poll() is None and time.monotonic() < deadline:
                try:
                    with opener.open(local + "/health/ready", timeout=1) as result:
                        if result.status == 200:
                            break
                except urllib.error.HTTPError as error:
                    reason = f"HTTP {error.code}"
                    error.close()
                except urllib.error.URLError as error:
                    if isinstance(error.reason, ssl.SSLCertVerificationError):
                        reason = f"certificate verification {error.reason.verify_code}"
                    else:
                        reason = type(error.reason).__name__
                except OSError as error:
                    reason = type(error).__name__
                time.sleep(0.2)
            else:
                raise RuntimeError(
                    f"RustFS verified TLS readiness did not succeed ({reason})"
                )
            print("Attachment fixture: RustFS verified TLS readiness passed")
            access, secret = provision_consumer(
                k, trusted_image, endpoint, rc, policy, root_id, root_key
            )
            apply(
                resource(
                    "Secret",
                    "fixture-attachment-consumer",
                    stringData={
                        "access-key-id": access,
                        "secret-access-key": secret,
                    },
                )
            )
        finally:
            forward.terminate()
            try:
                forward.wait(timeout=10)
            except subprocess.TimeoutExpired:
                forward.kill()
                forward.wait(timeout=5)
    return {
        "admission": True,
        "endpoint": f"https://{endpoint}:9000",
        "region": "us-east-1",
        "bucket": "chapchoo",
        "prefix": "attachments",
        "existingSecret": "fixture-attachment-consumer",
        "sessionTokenSource": "admin",
    }


def provision_consumer(k, image, endpoint, rc, policy, root_id, root_key):
    # rc's user-add API requires a positional password. Keep that child
    # process in an ephemeral fixture Pod; send values only via exec stdin.
    checked(
        k
        + [
            "run",
            "fixture-store-admin",
            f"--image={image}",
            "--image-pull-policy=Never",
            "--restart=Never",
            "--overrides",
            '{"spec":{"automountServiceAccountToken":false}}',
            "--command",
            "--",
            "sleep",
            "180",
        ],
        "disposable store admin",
    )
    checked(
        k
        + ["wait", "--for=condition=Ready", "pod/fixture-store-admin", "--timeout=60s"],
        "disposable store admin readiness",
    )
    command = k + ["exec", "-i", "fixture-store-admin", "--"]
    with rc.open("rb") as binary:
        copied = subprocess.run(
            command + ["sh", "-ec", "umask 077; cat >/tmp/rc; chmod 0700 /tmp/rc"],
            stdin=binary,
            capture_output=True,
            timeout=30,
            check=False,
        )
    if copied.returncode:
        raise RuntimeError("Copying verified fixture CLI failed; output withheld")
    checked(
        command + ["sh", "-ec", "umask 077; cat >/tmp/attachment-policy.json"],
        "scoped policy input",
        data=policy.read_text(),
    )
    access, secret = "consumer" + secrets.token_hex(8), secrets.token_hex(24)
    checked(
        command
        + [
            "sh",
            "-ec",
            """
        IFS= read -r root_id; IFS= read -r root_key; IFS= read -r access; IFS= read -r secret
        export RC_HOST_fixture="https://$root_id:$root_key@$1:9000"
        /tmp/rc bucket create fixture/chapchoo
        /tmp/rc admin user add fixture "$access" "$secret"
        /tmp/rc admin policy create fixture scoped-attachment /tmp/attachment-policy.json
        /tmp/rc admin policy attach fixture scoped-attachment --user "$access"
    """,
            "_",
            endpoint,
        ],
        "scoped RustFS user and policy",
        data=f"{root_id}\n{root_key}\n{access}\n{secret}\n",
    )
    checked(
        k + ["delete", "pod/fixture-store-admin", "--wait=true", "--timeout=35s"],
        "store admin teardown",
    )
    return access, secret
