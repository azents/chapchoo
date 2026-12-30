"""Verify offline chart rendering, role boundaries and preparation prerequisites."""

from __future__ import annotations

import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from typing import Any

import yaml

ROOT = Path(__file__).resolve().parents[2]
CHART = ROOT / "infra/charts/chapchoo"
FIXTURE = ROOT / "testenv/chapchoo/chart-values.yaml"
Manifest = dict[str, Any]


class ChartContractsTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        helm = shutil.which("helm")
        if helm is None:
            raise RuntimeError("Helm is required; chart contracts must not be skipped")
        cls.helm = helm

    def template(
        self,
        overrides: dict[str, Any] | None = None,
        *,
        fixture: bool = True,
        upgrade: bool = False,
    ) -> subprocess.CompletedProcess[str]:
        with tempfile.TemporaryDirectory(prefix="chapchoo-chart-") as temporary:
            command = [
                self.helm,
                "template",
                "contract",
                str(CHART),
                "--namespace",
                "contract",
                "--kube-version",
                "1.30.0",
            ]
            if fixture:
                command.extend(["-f", str(FIXTURE)])
            if upgrade:
                command.append("--is-upgrade")
            if overrides is not None:
                path = Path(temporary) / "values.json"
                path.write_text(json.dumps(overrides), encoding="utf-8")
                command.extend(["-f", str(path)])
            return subprocess.run(
                command, capture_output=True, text=True, check=False, timeout=30
            )

    def render(
        self,
        overrides: dict[str, Any] | None = None,
        *,
        upgrade: bool = False,
    ) -> list[Manifest]:
        result = self.template(overrides, upgrade=upgrade)
        self.assertEqual(result.returncode, 0, result.stderr)
        documents = list(yaml.safe_load_all(result.stdout))
        self.assertTrue(all(isinstance(doc, dict) for doc in documents))
        return documents

    def test_push_credentials_are_opt_in_and_limited_to_client(self) -> None:
        push = {"existingSecret": "apple", "topic": "com.chapchoo.ios.beta"}
        for settings in ({}, push):
            docs = self.render({"push": settings})
            pod = self.component(docs, "backend-combined")["spec"]["template"]["spec"]
            (backend,) = pod["containers"]
            env = self.environment(backend)
            self.assertEqual("CHAPCHOO_APNS_KEY_FILE" in env, bool(settings))
            self.assertNotIn("CHAPCHOO_PUSH_GATEWAY_LISTEN", env)
            self.assertNotIn("CHAPCHOO_PUSH_ENABLED", env)
            self.assertFalse(any(d["metadata"]["name"].endswith("-push") for d in docs))
        for settings in (
            {"gateway": {"enabled": True}},
            {"existingSecret": "apple"},
            {**push, "environment": "development"},
            {**push, "gateway": {"enabled": True, "ingressNamespace": "edge"}},
        ):
            with self.subTest(settings=settings):
                self.assertNotEqual(self.template({"push": settings}).returncode, 0)

    def test_gateway_isolates_keys_and_keeps_rpc_and_provider_access(self) -> None:
        push = {
            "existingSecret": "apple",
            "topic": "com.chapchoo.ios.beta",
            "gateway": {
                "enabled": True,
                "ingressNamespace": "edge",
                "ingressPodLabels": {"app": "controller"},
            },
        }
        for topology in ("combined", "separate"):
            docs = self.render(
                {
                    "backend": {"topology": topology, "changeRedisSecret": "live"},
                    "kubernetesProvider": {"enabled": True},
                    "push": push,
                }
            )
            selected = (
                "backend-combined" if topology == "combined" else "backend-client"
            )
            client = self.component(docs, selected)["spec"]["template"]
            pod = client["spec"]
            (backend,) = pod["containers"]
            env = self.environment(backend)
            self.assertEqual(env["CHAPCHOO_PUSH_GATEWAY_LISTEN"]["value"], "pod:8080")
            self.assertEqual(
                env["POD_IP"]["valueFrom"]["fieldRef"]["fieldPath"], "status.podIP"
            )
            self.assertIn(
                {"name": "push-http", "containerPort": 8080}, backend["ports"]
            )
            self.assertEqual(env["CHAPCHOO_APNS_ENVIRONMENT"]["value"], "production")
            self.assertEqual(
                env["CHAPCHOO_APNS_KEY_ID"]["valueFrom"]["secretKeyRef"]["name"],
                "apple",
            )
            mounts = {m["name"] for m in backend["volumeMounts"]}
            self.assertIn("push-keys", mounts)
            self.assertEqual("kubernetes-api" in mounts, topology == "combined")
            secret = next(
                v["secret"] for v in pod["volumes"] if v["name"] == "push-keys"
            )
            self.assertFalse(secret.get("optional", False))
            self.assertEqual(
                {item["key"] for item in secret["items"]},
                {"apns-key", "sender-seed", "gateway-credential"},
            )
            for key in ("APNS_KEY_ID", "APNS_TEAM_ID", "PUSH_GATEWAY_SENDER"):
                ref = env["CHAPCHOO_" + key]["valueFrom"]["secretKeyRef"]
                self.assertFalse(ref.get("optional", False))
            for doc in docs:
                if (
                    doc["kind"] in ("Deployment", "Job")
                    and doc["spec"]["template"] != client
                ):
                    self.assertNotIn("apple", json.dumps(doc["spec"]["template"]))
            service = next(
                d
                for d in self.kind(docs, "Service")
                if d["metadata"]["name"].endswith("-push")
            )
            self.assertEqual(service["spec"]["selector"], client["metadata"]["labels"])
            self.assertEqual(service["spec"]["ports"][0]["targetPort"], "push-http")
            policy = next(
                d
                for d in self.kind(docs, "NetworkPolicy")
                if d["metadata"]["name"] == service["metadata"]["name"]
            )
            ingress = policy["spec"]["ingress"]
            self.assertEqual(ingress[-1]["ports"][0]["port"], 8080)
            self.assertEqual(
                ingress[-1]["from"][0]["namespaceSelector"]["matchLabels"][
                    "kubernetes.io/metadata.name"
                ],
                "edge",
            )
            self.assertEqual(
                ingress[-1]["from"][0]["podSelector"]["matchLabels"],
                push["gateway"]["ingressPodLabels"],
            )
            if topology == "separate":
                self.assertEqual(ingress[0]["ports"][0]["port"], 50051)

    def test_distributed_delivery_requires_a_shared_broker(self) -> None:
        for settings in ({"topology": "separate"}, {"replicas": 2}):
            result = self.template({"backend": settings})
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("backend.changeRedisSecret", result.stderr)
            documents = self.render(
                {"backend": {**settings, "changeRedisSecret": "fixture-live"}}
            )
            for deployment in self.kind(documents, "Deployment"):
                for container in deployment["spec"]["template"]["spec"]["containers"]:
                    env = self.environment(container)
                    if container["name"] == "backend":
                        self.assertEqual(
                            env["CHAPCHOO_CHANGE_REDIS_URL"]["valueFrom"][
                                "secretKeyRef"
                            ],
                            {"name": "fixture-live", "key": "redis-url"},
                        )
                    else:
                        self.assertNotIn("CHAPCHOO_CHANGE_REDIS_URL", env)

    @staticmethod
    def kind(documents: list[Manifest], kind: str) -> list[Manifest]:
        return [document for document in documents if document["kind"] == kind]

    @staticmethod
    def component(documents: list[Manifest], component: str) -> Manifest:
        return next(
            document
            for document in documents
            if document["kind"] == "Deployment"
            and document["metadata"]["labels"]["app.kubernetes.io/component"]
            == component
        )

    @staticmethod
    def environment(container: Manifest) -> dict[str, Manifest]:
        return {entry["name"]: entry for entry in container["env"]}

    def test_desktop_api_origins_are_published_only_to_general_web(self) -> None:
        client = "https://client.example.invalid"
        control = "https://control.example.invalid"
        documents = self.render(
            {"desktopClientApiUrl": client, "desktopControlApiUrl": control}
        )
        general = self.component(documents, "general-web")
        admin = self.component(documents, "admin-web")
        general_env = self.environment(
            general["spec"]["template"]["spec"]["containers"][0]
        )
        admin_env = self.environment(admin["spec"]["template"]["spec"]["containers"][0])
        for name, origin in (
            ("CHAPCHOO_DESKTOP_CLIENT_API_URL", client),
            ("CHAPCHOO_DESKTOP_CONTROL_API_URL", control),
        ):
            self.assertEqual(general_env[name], {"name": name, "value": origin})
            self.assertNotIn(name, admin_env)

    def test_configured_attachment_connection_requires_explicit_prefix(self) -> None:
        connection = {
            "endpoint": "https://blob.example.invalid",
            "region": "us-east-1",
            "bucket": "fixture-bucket",
            "existingSecret": "fixture-attachments",
            "admission": False,
        }
        missing = self.template({"chatAttachments": connection})
        self.assertNotEqual(missing.returncode, 0)
        self.assertIn("chatAttachments.prefix is required", missing.stderr)
        documents = self.render(
            {
                "backend": {
                    "changeRedisSecret": "fixture-live",
                    "topology": "separate",
                },
                "chatAttachments": {**connection, "prefix": "purpose/attachments"},
            }
        )
        attached = []
        for deployment in self.kind(documents, "Deployment"):
            for container in deployment["spec"]["template"]["spec"]["containers"]:
                env = self.environment(container)
                if "CHAPCHOO_ATTACHMENT_S3_ENDPOINT" in env:
                    attached.append(env)
        self.assertEqual(len(attached), 3)
        for env in attached:
            self.assertEqual(
                env["CHAPCHOO_ATTACHMENT_S3_PREFIX"]["value"],
                "purpose/attachments",
            )
            self.assertEqual(env["CHAPCHOO_ATTACHMENT_ADMISSION"]["value"], "false")
        public_settings = [
            "CHAPCHOO_ATTACHMENT_ADMISSION",
            "CHAPCHOO_ATTACHMENT_S3_ENDPOINT",
            "CHAPCHOO_ATTACHMENT_S3_REGION",
            "CHAPCHOO_ATTACHMENT_S3_BUCKET",
            "CHAPCHOO_ATTACHMENT_S3_PREFIX",
        ]
        private_settings = [
            "CHAPCHOO_ATTACHMENT_S3_ACCESS_KEY_ID",
            "CHAPCHOO_ATTACHMENT_S3_SECRET_ACCESS_KEY",
            "CHAPCHOO_ATTACHMENT_S3_SESSION_TOKEN",
        ]
        declaration = "CHAPCHOO_ATTACHMENT_DEPLOYED_PRIVATE_FIELDS"

        def role_environment(
            role: str, rendered: list[Manifest] = documents
        ) -> dict[str, Manifest]:
            deployment = self.component(rendered, role)
            return self.environment(
                deployment["spec"]["template"]["spec"]["containers"][0]
            )

        admin = role_environment("backend-admin")
        self.assertEqual(admin[declaration]["value"], ",".join(private_settings[:-1]))
        for name in private_settings:
            self.assertNotIn(name, admin)
        for role in ["backend-client", "backend-control"]:
            consumer = role_environment(role)
            self.assertNotIn(declaration, consumer)
            for name in public_settings:
                self.assertEqual(consumer[name], admin[name])
            for name in private_settings[:-1]:
                self.assertIn("secretKeyRef", consumer[name]["valueFrom"])
            self.assertNotIn(private_settings[-1], consumer)
        token = private_settings[-1]
        for source in ["admin", "secret"]:
            with self.subTest(source=source):
                rendered = self.render(
                    {
                        "backend": {
                            "changeRedisSecret": "fixture-live",
                            "topology": "separate",
                        },
                        "chatAttachments": {
                            **connection,
                            "prefix": "purpose/attachments",
                            "sessionTokenSource": source,
                        },
                    }
                )
                admin = role_environment("backend-admin", rendered)
                self.assertNotIn(token, admin)
                self.assertEqual(
                    admin[declaration]["value"],
                    ",".join(
                        private_settings
                        if source == "secret"
                        else private_settings[:-1]
                    ),
                )
                for role in ["backend-client", "backend-control"]:
                    consumer = role_environment(role, rendered)
                    if source == "secret":
                        self.assertEqual(
                            consumer[token]["valueFrom"]["secretKeyRef"]["key"],
                            "session-token",
                        )
                        self.assertNotIn(
                            "optional", consumer[token]["valueFrom"]["secretKeyRef"]
                        )
                    else:
                        self.assertNotIn(token, consumer)

    def test_one_fixed_job_has_both_controller_hooks_on_install_and_upgrade(
        self,
    ) -> None:
        installs = self.render()
        upgrades = self.render(upgrade=True)
        self.assertEqual(len(self.kind(installs, "Job")), 1)
        self.assertEqual(len(self.kind(upgrades, "Job")), 1)
        job = self.kind(installs, "Job")[0]
        self.assertEqual(
            job["metadata"]["name"], self.kind(upgrades, "Job")[0]["metadata"]["name"]
        )
        self.assertNotIn("generateName", job["metadata"])
        self.assertEqual(
            job["metadata"]["annotations"],
            {
                "helm.sh/hook": "pre-install,pre-upgrade",
                "helm.sh/hook-weight": "-10",
                "helm.sh/hook-delete-policy": "before-hook-creation,hook-succeeded",
                "argocd.argoproj.io/hook": "PreSync",
                "argocd.argoproj.io/sync-wave": "-10",
                "argocd.argoproj.io/hook-delete-policy": "BeforeHookCreation,HookSucceeded",
            },
        )
        spec = job["spec"]
        self.assertEqual(spec["backoffLimit"], 0)
        self.assertGreaterEqual(spec["activeDeadlineSeconds"], 30)
        self.assertLessEqual(spec["activeDeadlineSeconds"], 3600)
        self.assertNotIn("ttlSecondsAfterFinished", spec)
        pod = spec["template"]["spec"]
        self.assertEqual(pod["restartPolicy"], "Never")
        self.assertFalse(pod["automountServiceAccountToken"])
        self.assertNotIn("serviceAccountName", pod)
        self.assertNotIn("volumes", pod)
        container = pod["containers"][0]
        self.assertEqual(container["args"], ["prepare"])
        self.assertNotIn("envFrom", container)
        env = self.environment(container)
        self.assertEqual(set(env), {"CHAPCHOO_POSTGRES_URL", "CHAPCHOO_SECRET_KEY"})
        self.assertEqual(
            env["CHAPCHOO_POSTGRES_URL"]["valueFrom"]["secretKeyRef"],
            {"name": "fixture-postgres", "key": "postgres-url", "optional": False},
        )
        self.assertEqual(
            env["CHAPCHOO_SECRET_KEY"]["valueFrom"]["secretKeyRef"],
            {
                "name": "fixture-secret-key",
                "key": "secret-key",
                "optional": False,
            },
        )

    def test_chart_never_provisions_credentials_or_later_hook_dependencies(
        self,
    ) -> None:
        documents = self.render()
        self.assertEqual(
            {document["kind"] for document in documents},
            {"Job", "Deployment", "Service", "Ingress", "NetworkPolicy"},
        )
        for path in (CHART / "templates").iterdir():
            self.assertNotIn("lookup ", path.read_text(encoding="utf-8"))
        for document in self.kind(documents, "Deployment") + self.kind(
            documents, "Job"
        ):
            pod = document["spec"]["template"]["spec"]
            self.assertFalse(pod["automountServiceAccountToken"])
            self.assertGreaterEqual(pod["terminationGracePeriodSeconds"], 30)
            self.assertNotIn("hostNetwork", pod)
            for container in pod["containers"]:
                self.assertNotIn("hostPort", json.dumps(container))
                self.assertTrue(container["securityContext"]["runAsNonRoot"])
                self.assertEqual(container["securityContext"]["runAsUser"], 10001)
                self.assertFalse(
                    container["securityContext"]["allowPrivilegeEscalation"]
                )

    def test_combined_and_separate_backends_share_data_and_distinct_private_services(
        self,
    ) -> None:
        for topology, roles in (
            ("combined", ["combined"]),
            ("separate", ["client", "admin", "control"]),
        ):
            with self.subTest(topology=topology):
                documents = self.render(
                    {
                        "backend": {
                            "changeRedisSecret": "fixture-live",
                            "topology": topology,
                        }
                    }
                )
                for role in roles:
                    deployment = self.component(documents, f"backend-{role}")
                    container = deployment["spec"]["template"]["spec"]["containers"][0]
                    self.assertEqual(
                        container["args"],
                        [
                            "serve",
                            "--groups",
                            "client,admin,control" if role == "combined" else role,
                        ],
                    )
                    env = self.environment(container)
                    self.assertEqual(
                        env["CHAPCHOO_POSTGRES_URL"]["valueFrom"]["secretKeyRef"][
                            "name"
                        ],
                        "fixture-postgres",
                    )
                    self.assertEqual(
                        env["CHAPCHOO_SECRET_KEY"]["valueFrom"]["secretKeyRef"]["name"],
                        "fixture-secret-key",
                    )
                    self.assertNotIn("CHAPCHOO_SQLITE_PATH", env)
                    self.assertEqual(
                        container["livenessProbe"]["grpc"]["service"],
                        "chapchoo.liveness",
                    )
                    self.assertEqual(
                        container["readinessProbe"]["grpc"]["service"],
                        "chapchoo.accounts.Installation"
                        if role == "admin"
                        else "chapchoo.control.ProviderConnection"
                        if role == "control"
                        else "chapchoo.accounts.TeamManagement",
                    )
                    self.assertGreater(container["readinessProbe"]["timeoutSeconds"], 5)
                    self.assertGreaterEqual(
                        container["startupProbe"]["periodSeconds"]
                        * container["startupProbe"]["failureThreshold"],
                        60,
                    )
                services = self.kind(documents, "Service")
                for role, port in (
                    ("general", 50051),
                    ("admin", 50052),
                    ("control", 50051),
                ):
                    service = next(
                        entry
                        for entry in services
                        if entry["metadata"]["name"].endswith(f"-{role}-grpc")
                    )
                    self.assertEqual(service["spec"]["type"], "ClusterIP")
                    self.assertEqual(service["spec"]["ports"][0]["port"], port)
                    self.assertEqual(
                        service["spec"]["selector"]["app.kubernetes.io/component"],
                        "backend-combined"
                        if topology == "combined"
                        else f"backend-{'client' if role == 'general' else role}",
                    )
                self.assertTrue(
                    all(service["spec"]["type"] == "ClusterIP" for service in services)
                )

    def test_web_units_have_only_selected_listener_origin_and_rpc_configuration(
        self,
    ) -> None:
        documents = self.render()
        for role, port, prefix in (("general", 3003, ""), ("admin", 3004, "/admin")):
            peer = "admin" if role == "general" else "general"
            deployment = self.component(documents, f"{role}-web")
            container = deployment["spec"]["template"]["spec"]["containers"][0]
            self.assertEqual(container["args"], ["serve", "--groups", "--web", role])
            self.assertEqual(
                set(self.environment(container)),
                {
                    f"CHAPCHOO_{role.upper()}_WEB_URL",
                    f"CHAPCHOO_{role.upper()}_WEB_LISTEN",
                    f"CHAPCHOO_{role.upper()}_BACKEND_URL",
                    f"CHAPCHOO_{peer.upper()}_WEB_URL",
                },
            )
            self.assertNotIn(
                f"CHAPCHOO_{peer.upper()}_BACKEND_URL", self.environment(container)
            )
            for entry in container["env"]:
                self.assertNotIn("valueFrom", entry)
            self.assertEqual(
                self.environment(container)[f"CHAPCHOO_{role.upper()}_WEB_LISTEN"][
                    "value"
                ],
                f"0.0.0.0:{port}",
            )
            for probe in ("startupProbe", "livenessProbe", "readinessProbe"):
                self.assertEqual(
                    container[probe]["httpGet"],
                    {"path": f"{prefix}/health", "port": port, "scheme": "HTTP"},
                )
            self.assertNotIn("CHAPCHOO_COMPILED_BASE_PATH", self.environment(container))

    def test_each_web_can_run_independently_without_backend_credentials_or_job(
        self,
    ) -> None:
        for role in ("general", "admin"):
            other = "admin" if role == "general" else "general"
            documents = self.render(
                {
                    "backend": {"enabled": False},
                    "database": {"existingSecret": ""},
                    "secretKey": {"existingSecret": ""},
                    role: {"backendUrl": f"https://{role}-rpc.example.invalid"},
                    other: {"enabled": False},
                    "grpcIngress": {"enabled": False},
                }
            )
            self.assertEqual(len(self.kind(documents, "Deployment")), 1)
            self.assertEqual(self.kind(documents, "Job"), [])
            self.assertEqual(len(self.kind(documents, "Service")), 1)
            self.assertNotIn("secretKeyRef", json.dumps(documents))
            self.assertEqual(
                self.environment(
                    self.component(documents, f"{role}-web")["spec"]["template"][
                        "spec"
                    ]["containers"][0]
                )[f"CHAPCHOO_{role.upper()}_BACKEND_URL"]["value"],
                f"https://{role}-rpc.example.invalid",
            )

    def test_tls_edges_preserve_distinct_routes_without_plaintext_public_services(
        self,
    ) -> None:
        documents = self.render()
        grpc_hosts = set()
        for ingress in self.kind(documents, "Ingress"):
            annotations = ingress["metadata"]["annotations"]
            self.assertEqual(
                annotations["nginx.ingress.kubernetes.io/ssl-redirect"], "true"
            )
            self.assertEqual(
                annotations["nginx.ingress.kubernetes.io/force-ssl-redirect"], "true"
            )
            self.assertNotIn("nginx.ingress.kubernetes.io/rewrite-target", annotations)
            spec = ingress["spec"]
            self.assertTrue(spec["ingressClassName"])
            self.assertTrue(spec["tls"][0]["secretName"])
            self.assertEqual(spec["tls"][0]["hosts"][0], spec["rules"][0]["host"])
            if ingress["metadata"]["name"].endswith("-grpc"):
                self.assertEqual(
                    annotations["nginx.ingress.kubernetes.io/backend-protocol"], "GRPC"
                )
                grpc_hosts.add(spec["rules"][0]["host"])
                self.assertEqual(spec["rules"][0]["http"]["paths"][0]["path"], "/")
        self.assertEqual(
            grpc_hosts, {"rpc.example.invalid", "admin-rpc.example.invalid"}
        )
        private_admin = self.render({"grpcIngress": {"admin": {"enabled": False}}})
        self.assertFalse(
            any(
                ingress["metadata"]["name"].endswith("-admin-grpc")
                for ingress in self.kind(private_admin, "Ingress")
            )
        )

    def test_generated_setup_proof_is_separate_ordered_and_narrowly_authorized(
        self,
    ) -> None:
        overrides = {"setupProof": {"existingSecret": ""}}
        documents = self.render(overrides)
        repeated = self.render(overrides)
        self.assertEqual(documents, repeated)
        self.assertEqual(self.kind(documents, "Secret"), [])
        jobs = self.kind(documents, "Job")
        self.assertEqual(len(jobs), 2)
        bootstrap = next(
            j for j in jobs if j["metadata"]["name"].endswith("-setup-proof")
        )
        prepare = next(j for j in jobs if j["metadata"]["name"].endswith("-prepare"))
        self.assertEqual(
            bootstrap["metadata"]["annotations"]["helm.sh/hook-weight"], "-20"
        )
        self.assertEqual(
            bootstrap["metadata"]["annotations"]["argocd.argoproj.io/sync-wave"], "-20"
        )
        self.assertEqual(
            prepare["metadata"]["annotations"]["helm.sh/hook-weight"], "-10"
        )
        pod = bootstrap["spec"]["template"]["spec"]
        self.assertTrue(pod["automountServiceAccountToken"])
        self.assertFalse(
            prepare["spec"]["template"]["spec"]["automountServiceAccountToken"]
        )
        self.assertEqual(bootstrap["spec"]["backoffLimit"], 0)
        env = self.environment(pod["containers"][0])
        self.assertEqual(
            set(env), {"POD_NAMESPACE", "SETUP_SECRET_NAME", "SETUP_SECRET_KEY"}
        )
        self.assertNotIn("secretKeyRef", json.dumps(env))
        name = bootstrap["metadata"]["name"]
        self.assertEqual(pod["serviceAccountName"], name)
        (role,) = self.kind(documents, "Role")
        self.assertEqual(
            role["rules"],
            [
                {
                    "apiGroups": [""],
                    "resources": ["secrets"],
                    "resourceNames": [name],
                    "verbs": ["get"],
                },
                {"apiGroups": [""], "resources": ["secrets"], "verbs": ["create"]},
            ],
        )
        for kind in ["Role", "RoleBinding", "ServiceAccount"]:
            (item,) = self.kind(documents, kind)
            self.assertEqual(
                item["metadata"]["annotations"]["helm.sh/hook-weight"], "-30"
            )
        backend = self.component(documents, "backend-combined")
        backend_env = self.environment(
            backend["spec"]["template"]["spec"]["containers"][0]
        )
        self.assertEqual(
            backend_env["CHAPCHOO_SETUP_PROOF"]["valueFrom"]["secretKeyRef"]["name"],
            name,
        )
        self.assertNotIn(
            "CHAPCHOO_SETUP_PROOF",
            self.environment(prepare["spec"]["template"]["spec"]["containers"][0]),
        )
        explicit = self.render()
        self.assertEqual(self.kind(explicit, "Role"), [])
        self.assertEqual(len(self.kind(explicit, "Job")), 1)

    def test_smtp_tls_relay_can_be_unauthenticated_and_rejects_unsafe_settings(
        self,
    ) -> None:
        mail = {
            "enabled": True,
            "sender": "mail@example.invalid",
            "host": "smtp.example.invalid",
            "tls": "implicit",
            "port": 465,
        }
        documents = self.render({"mail": mail})
        backend = self.component(documents, "backend-combined")
        env = self.environment(backend["spec"]["template"]["spec"]["containers"][0])
        self.assertEqual(env["CHAPCHOO_SMTP_PORT"]["value"], "465")
        self.assertNotIn("CHAPCHOO_SMTP_USERNAME", env)
        self.assertNotIn("CHAPCHOO_SMTP_PASSWORD", env)
        for invalid in [{"port": 0}, {"port": 65536}, {"tls": "loopback-plaintext"}]:
            self.assertNotEqual(
                self.template({"mail": {**mail, **invalid}}).returncode, 0
            )

    def test_mail_credentials_are_backend_only_and_not_preparation_prerequisites(
        self,
    ) -> None:
        documents = self.render(
            {
                "mail": {
                    "enabled": True,
                    "sender": "mail@example.invalid",
                    "host": "smtp.example.invalid",
                    "existingCredentialsSecret": "fixture-mail",
                }
            }
        )
        backend = self.component(documents, "backend-combined")
        env = self.environment(backend["spec"]["template"]["spec"]["containers"][0])
        self.assertEqual(env["CHAPCHOO_SMTP_HOST"]["value"], "smtp.example.invalid")
        self.assertEqual(env["CHAPCHOO_SMTP_TLS"]["value"], "starttls")
        self.assertEqual(
            env["CHAPCHOO_SMTP_PASSWORD"]["valueFrom"]["secretKeyRef"]["name"],
            "fixture-mail",
        )
        for deployment in self.kind(documents, "Deployment"):
            if deployment != backend:
                self.assertNotIn("fixture-mail", json.dumps(deployment))
        self.assertNotIn("fixture-mail", json.dumps(self.kind(documents, "Job")))

    def test_grpc_and_root_web_collisions_fail_without_rejecting_distinct_routes(
        self,
    ) -> None:
        for role in ("general", "admin"):
            result = self.template(
                {"grpcIngress": {role: {"host": "chapchoo.example.invalid"}}}
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("gRPC catch-all and a root web Ingress", result.stderr)
        # The fixture's root General and /admin web routes share a host safely.
        self.render()
        # A non-root web prefix remains more specific than the gRPC catch-all.
        self.render(
            {
                "general": {
                    "publicUrl": "https://chapchoo.example.invalid/app",
                },
                "grpcIngress": {"general": {"host": "chapchoo.example.invalid"}},
            }
        )
        # Distinct controllers do not produce duplicate ingress-nginx locations.
        self.render(
            {
                "grpcIngress": {
                    "className": "other-nginx",
                    "general": {"host": "chapchoo.example.invalid"},
                }
            }
        )
        self.render(
            {
                "general": {"enabled": False},
                "grpcIngress": {"general": {"host": "chapchoo.example.invalid"}},
            }
        )

    def test_backend_only_keeps_edges_off_and_uses_the_same_pinned_prepare_image(
        self,
    ) -> None:
        digest = "sha256:" + "a" * 64
        documents = self.render(
            {
                "general": {"enabled": False},
                "admin": {"enabled": False},
                "backend": {"image": {"digest": digest}},
                "webIngress": {"enabled": False},
                "grpcIngress": {"enabled": False},
                "imagePullSecrets": [{"name": "fixture-pull-secret"}],
            }
        )
        self.assertEqual(len(self.kind(documents, "Job")), 1)
        self.assertEqual(len(self.kind(documents, "Deployment")), 1)
        self.assertEqual(len(self.kind(documents, "Service")), 4)
        self.assertEqual(self.kind(documents, "Ingress"), [])
        for document in self.kind(documents, "Job") + self.kind(
            documents, "Deployment"
        ):
            pod = document["spec"]["template"]["spec"]
            self.assertEqual(pod["imagePullSecrets"], [{"name": "fixture-pull-secret"}])
            self.assertEqual(
                pod["containers"][0]["image"],
                f"registry.example.invalid/chapchoo/backend@{digest}",
            )

    def test_missing_or_unsafe_configuration_fails_rendering(self) -> None:
        default = self.template(fixture=False)
        self.assertNotEqual(default.returncode, 0)
        invalid = [
            {"setupProof": {"existingSecret": "", "key": "different.field"}},
            {"prerequisitesConfirmed": False},
            {"database": {"existingSecret": ""}},
            {"secretKey": {"existingSecret": ""}},
            {"backend": {"image": {"repository": ""}}},
            {"backend": {"topology": "unknown"}},
            {"backend": {"service": {"type": "LoadBalancer"}}},
            {"terminationGracePeriodSeconds": 25},
            {"prepare": {"activeDeadlineSeconds": 0}},
            {"prepare": {"activeDeadlineSeconds": 4000}},
            {"general": {"publicUrl": "http://localhost:3003"}},
            {"admin": {"publicUrl": "http://admin.example.invalid"}},
            {"general": {"publicUrl": "https://u:p@example.invalid"}},
            {"general": {"publicUrl": "https://example.invalid/?untrusted=1"}},
            {"general": {"publicUrl": "https://example.invalid/#untrusted"}},
            {"admin": {"publicUrl": "https://example.invalid//admin"}},
            {"admin": {"publicUrl": "https://example.invalid/%61dmin"}},
            {
                "admin": {
                    "publicUrl": "https://example.invalid/admin/..",
                }
            },
            {"admin": {"backendUrl": "https://rpc.example.invalid/rewritten"}},
            {"admin": {"backendUrl": "https://u:p@rpc.example.invalid"}},
            {"admin": {"backendUrl": "https://rpc.example.invalid/%2f"}},
            {"backend": {"enabled": False}, "grpcIngress": {"enabled": False}},
            {"grpcIngress": {"general": {"existingTlsSecret": ""}}},
            {"grpcIngress": {"admin": {"host": "rpc.example.invalid"}}},
            {"grpcIngress": {"className": ""}},
            {"grpcIngress": {"general": {"host": "127.0.0.1"}}},
            {"grpcIngress": {"general": {"host": "bad..example.invalid"}}},
            {"grpcIngress": {"controller": "unknown-controller"}},
            {"webIngress": {"existingTlsSecret": ""}},
            {"general": {"publicUrl": "https://chapchoo.example.invalid:444"}},
            {
                "admin": {
                    "publicUrl": "https://chapchoo.example.invalid:443",
                }
            },
            {
                "backend": {"enabled": False},
                "general": {"enabled": False},
                "admin": {"enabled": False},
                "webIngress": {"enabled": False},
                "grpcIngress": {"enabled": False},
            },
            {"mail": {"enabled": True}},
        ]
        for overrides in invalid:
            with self.subTest(overrides=overrides):
                result = self.template(overrides)
                self.assertNotEqual(
                    result.returncode, 0, "Unsafe settings unexpectedly rendered"
                )

    def test_peer_listener_is_internal_and_restricted_to_server_workloads(self) -> None:
        documents = self.render(
            {
                "backend": {
                    "changeRedisSecret": "fixture-live",
                    "topology": "separate",
                    "groupReplicas": {"client": 2, "admin": 3, "control": 4},
                }
            }
        )
        for group, replicas in (("client", 2), ("admin", 3), ("control", 4)):
            deployment = self.component(documents, f"backend-{group}")
            self.assertEqual(deployment["spec"]["replicas"], replicas)
            env = self.environment(
                deployment["spec"]["template"]["spec"]["containers"][0]
            )
            self.assertEqual("CHAPCHOO_PEER_LISTEN" in env, group == "control")
        control = self.component(documents, "backend-control")
        env = self.environment(control["spec"]["template"]["spec"]["containers"][0])
        self.assertEqual(
            env["CHAPCHOO_PEER_ADVERTISE"]["value"], "http://$(POD_IP):50053"
        )
        policy = self.kind(documents, "NetworkPolicy")[0]["spec"]
        peer_rule = next(
            rule for rule in policy["ingress"] if rule["ports"][0]["port"] == 50053
        )
        allowed = peer_rule["from"][0]["podSelector"]
        self.assertEqual(
            allowed["matchLabels"]["app.kubernetes.io/instance"], "contract"
        )
        self.assertEqual(
            allowed["matchExpressions"][0]["values"],
            ["backend-combined", "backend-client", "backend-admin", "backend-control"],
        )
        for ingress in self.kind(documents, "Ingress"):
            self.assertNotIn("-peer", json.dumps(ingress))

    def test_kubernetes_provider_opt_in_supplies_complete_sa_defaults(self) -> None:
        for topology, controls in (
            ("combined", ["combined"]),
            ("separate", ["control"]),
        ):
            with self.subTest(topology=topology):
                documents = self.render(
                    {
                        "kubernetesProvider": {"enabled": True},
                        "backend": {
                            "changeRedisSecret": "fixture-live",
                            "topology": topology,
                        },
                    }
                )
                deployment = self.component(documents, "computer-provider")
                pod = deployment["spec"]["template"]["spec"]
                container = pod["containers"][0]
                env = self.environment(container)
                backend = self.component(documents, f"backend-{controls[0]}")
                control_pod = backend["spec"]["template"]["spec"]
                control_env = self.environment(control_pod["containers"][0])
                self.assertEqual(deployment["spec"]["strategy"], {"type": "Recreate"})
                self.assertEqual(
                    container["args"], ["computer-provider", "--in-cluster"]
                )
                self.assertEqual(
                    container["image"], control_pod["containers"][0]["image"]
                )
                self.assertEqual(
                    env["CHAPCHOO_COMPUTER_IMAGE"]["value"], container["image"]
                )
                self.assertEqual(
                    env["CHAPCHOO_PROVIDER_AUTH_METHOD"]["value"], "service-account"
                )
                self.assertEqual(
                    env["CHAPCHOO_PROVIDER_AUTH_FILE"]["value"],
                    "/var/run/chapchoo/provider-auth/credential",
                )
                self.assertEqual(
                    env["CHAPCHOO_CONTROL_ENDPOINT"]["value"],
                    "http://contract-chapchoo-control-grpc.contract.svc:50051",
                )
                token = pod["volumes"][0]["projected"]["sources"][0][
                    "serviceAccountToken"
                ]
                self.assertEqual(token["audience"], "chapchoo-provider-auth")
                binding = json.loads(
                    control_env["CHAPCHOO_PROVIDER_BOOTSTRAP_CONFIG"]["value"]
                )
                self.assertEqual(
                    binding,
                    {
                        "serviceAccounts": [
                            {
                                "providerId": "contract-chapchoo-kubernetes",
                                "namespace": "contract",
                                "serviceAccount": "contract-chapchoo-provider",
                                "audience": token["audience"],
                            }
                        ],
                        "secretKeyProviderIds": [],
                        "trustProviderIds": [],
                    },
                )
                self.assertEqual(
                    control_pod["serviceAccountName"], "contract-chapchoo-control"
                )
                self.assertFalse(control_pod["automountServiceAccountToken"])
                self.assertEqual(
                    control_pod["volumes"][0]["projected"]["sources"][0],
                    {
                        "serviceAccountToken": {
                            "path": "token",
                            "expirationSeconds": 3600,
                        }
                    },
                )
                review = self.kind(documents, "ClusterRole")[0]
                self.assertEqual(
                    review["rules"],
                    [
                        {
                            "apiGroups": ["authentication.k8s.io"],
                            "resources": ["tokenreviews"],
                            "verbs": ["create"],
                        }
                    ],
                )
                review_binding = self.kind(documents, "ClusterRoleBinding")[0]
                self.assertEqual(
                    review_binding["subjects"],
                    [
                        {
                            "kind": "ServiceAccount",
                            "name": "contract-chapchoo-control",
                            "namespace": "contract",
                        }
                    ],
                )
                namespace = self.kind(documents, "Namespace")[0]
                self.assertEqual(
                    namespace["metadata"]["name"], "contract-chapchoo-computers"
                )
                self.assertEqual(
                    namespace["metadata"]["annotations"],
                    {
                        "helm.sh/resource-policy": "keep",
                        "argocd.argoproj.io/sync-options": "Prune=false,Delete=false",
                    },
                )
                role = self.kind(documents, "Role")[0]
                self.assertEqual(
                    role["metadata"]["namespace"], namespace["metadata"]["name"]
                )
                self.assertEqual(
                    role["rules"],
                    [
                        {
                            "apiGroups": [""],
                            "resources": ["pods"],
                            "verbs": ["get", "list", "watch", "create", "delete"],
                        },
                        {
                            "apiGroups": [""],
                            "resources": ["persistentvolumeclaims", "secrets"],
                            "verbs": ["get", "create", "delete"],
                        },
                    ],
                )
                computer = next(
                    d
                    for d in self.kind(documents, "ServiceAccount")
                    if d["metadata"]["name"].endswith("-computer")
                )
                self.assertFalse(computer["automountServiceAccountToken"])
                self.assertNotIn("CHAPCHOO_SECRET_KEY", env)
                self.assertNotIn("CHAPCHOO_POSTGRES_URL", env)
                self.assertEqual(len(self.kind(documents, "Job")), 1)
                if topology == "separate":
                    for group in ("client", "admin"):
                        other = self.component(documents, f"backend-{group}")
                        other_pod = other["spec"]["template"]["spec"]
                        self.assertNotIn("serviceAccountName", other_pod)
                        self.assertNotIn(
                            "CHAPCHOO_PROVIDER_BOOTSTRAP_CONFIG",
                            self.environment(other_pod["containers"][0]),
                        )

    def test_kubernetes_provider_disabled_by_default_and_advanced_overrides(
        self,
    ) -> None:
        defaults = self.render()
        self.assertFalse(self.kind(defaults, "Namespace"))
        self.assertFalse(self.kind(defaults, "ClusterRole"))
        self.assertEqual(len(self.kind(defaults, "Deployment")), 3)
        provider = {
            "enabled": True,
            "id": "custom",
            "name": "Custom Kubernetes",
            "managedNamespace": "execution",
            "createManagedNamespace": False,
            "authentication": {"audience": "custom-audience"},
            "computerImage": {
                "repository": "registry.example.invalid/connector",
                "tag": "explicit",
            },
        }
        documents = self.render({"kubernetesProvider": provider})
        self.assertFalse(self.kind(documents, "Namespace"))
        container = self.component(documents, "computer-provider")["spec"]["template"][
            "spec"
        ]["containers"][0]
        env = self.environment(container)
        self.assertEqual(env["CHAPCHOO_PROVIDER_ID"]["value"], "custom")
        self.assertEqual(env["CHAPCHOO_PROVIDER_NAME"]["value"], "Custom Kubernetes")
        self.assertEqual(env["CHAPCHOO_KUBERNETES_NAMESPACE"]["value"], "execution")
        self.assertEqual(
            env["CHAPCHOO_COMPUTER_IMAGE"]["value"],
            "registry.example.invalid/connector:explicit",
        )
        for unsafe in (
            {"managedNamespace": "contract"},
            {"createManagedNamespace": False},
            {"authentication": {"method": "trust"}},
            {"authentication": {"existingCredentialSecret": "arbitrary-token"}},
            {"image": {"tag": "partial"}},
            {"computerImage": {"digest": "sha256:" + "a" * 64}},
        ):
            with self.subTest(unsafe=unsafe):
                self.assertNotEqual(
                    self.template(
                        {"kubernetesProvider": {"enabled": True, **unsafe}}
                    ).returncode,
                    0,
                )

    def test_provider_images_inherit_the_complete_backend_digest(self) -> None:
        digest = "sha256:" + "a" * 64
        documents = self.render(
            {
                "backend": {"image": {"digest": digest}},
                "kubernetesProvider": {"enabled": True},
            }
        )
        container = self.component(documents, "computer-provider")["spec"]["template"][
            "spec"
        ]["containers"][0]
        self.assertEqual(
            container["image"], "registry.example.invalid/chapchoo/backend@" + digest
        )
        self.assertEqual(
            self.environment(container)["CHAPCHOO_COMPUTER_IMAGE"]["value"],
            container["image"],
        )

    def test_protected_auth_issuer_is_finite_root_only_and_precedes_provider(
        self,
    ) -> None:
        overrides = {
            "kubernetesProvider": {
                "enabled": True,
                "authentication": {"method": "secret-key"},
            }
        }
        for upgrade in (False, True):
            documents = self.render(overrides, upgrade=upgrade)
            issuer = next(
                d
                for d in self.kind(documents, "Job")
                if d["metadata"]["name"].endswith("-provider-credential")
            )
            pod = issuer["spec"]["template"]["spec"]
            container = pod["containers"][0]
            self.assertEqual(
                container["args"],
                [
                    "provider-credential",
                    "--provider-id",
                    "contract-chapchoo-kubernetes",
                    "--secret-name",
                    "contract-chapchoo-provider-credential",
                    "--namespace",
                    "contract",
                    "--in-cluster",
                ],
            )
            env = self.environment(container)
            self.assertEqual(set(env), {"CHAPCHOO_SECRET_KEY"})
            self.assertEqual(
                env["CHAPCHOO_SECRET_KEY"]["valueFrom"]["secretKeyRef"],
                {"name": "fixture-secret-key", "key": "secret-key"},
            )
            self.assertEqual(issuer["spec"]["backoffLimit"], 0)
            self.assertEqual(pod["restartPolicy"], "Never")
            self.assertLess(
                int(issuer["metadata"]["annotations"]["argocd.argoproj.io/sync-wave"]),
                0,
            )
            self.assertEqual(
                issuer["metadata"]["annotations"]["helm.sh/hook"],
                "pre-install,pre-upgrade",
            )
            role = next(
                d
                for d in self.kind(documents, "Role")
                if d["metadata"]["name"].endswith("-provider-credential")
            )
            self.assertEqual(
                role["rules"],
                [
                    {
                        "apiGroups": [""],
                        "resources": ["secrets"],
                        "resourceNames": ["contract-chapchoo-provider-credential"],
                        "verbs": ["get"],
                    },
                    {"apiGroups": [""], "resources": ["secrets"], "verbs": ["create"]},
                ],
            )
            provider_pod = self.component(documents, "computer-provider")["spec"][
                "template"
            ]["spec"]
            self.assertEqual(
                provider_pod["volumes"][0]["secret"]["secretName"],
                "contract-chapchoo-provider-credential",
            )
            self.assertNotIn("fixture-secret-key", json.dumps(provider_pod))
            self.assertFalse(self.kind(documents, "ClusterRole"))
            control = self.component(documents, "backend-combined")["spec"]["template"][
                "spec"
            ]
            permit = json.loads(
                self.environment(control["containers"][0])[
                    "CHAPCHOO_PROVIDER_BOOTSTRAP_CONFIG"
                ]["value"]
            )
            self.assertEqual(
                permit,
                {
                    "serviceAccounts": [],
                    "secretKeyProviderIds": ["contract-chapchoo-kubernetes"],
                    "trustProviderIds": [],
                },
            )
            self.assertFalse(control["automountServiceAccountToken"])
            self.assertNotIn("serviceAccountName", control)
        existing = self.render(
            {
                "kubernetesProvider": {
                    "enabled": True,
                    "authentication": {
                        "method": "secret-key",
                        "existingCredentialSecret": "preissued",
                    },
                }
            }
        )
        self.assertEqual(len(self.kind(existing, "Job")), 1)
        self.assertEqual(
            self.component(existing, "computer-provider")["spec"]["template"]["spec"][
                "volumes"
            ][0]["secret"]["secretName"],
            "preissued",
        )

    def test_external_control_requires_explicit_endpoint_and_independent_trust(
        self,
    ) -> None:
        overrides = {
            "backend": {"enabled": False},
            "general": {"enabled": False},
            "admin": {"enabled": False},
            "webIngress": {"enabled": False},
            "grpcIngress": {"enabled": False},
            "kubernetesProvider": {"enabled": True},
        }
        self.assertNotEqual(self.template(overrides).returncode, 0)
        overrides["kubernetesProvider"]["controlEndpoint"] = (
            "http://control.example.invalid:50051"
        )
        documents = self.render(overrides)
        self.assertFalse(self.kind(documents, "ClusterRole"))
        self.assertFalse(self.kind(documents, "Job"))
        env = self.environment(
            self.component(documents, "computer-provider")["spec"]["template"]["spec"][
                "containers"
            ][0]
        )
        self.assertEqual(
            env["CHAPCHOO_CONTROL_ENDPOINT"]["value"],
            "http://control.example.invalid:50051",
        )

    def test_argocd_example_is_a_full_sync_reference_not_a_secret_provider(
        self,
    ) -> None:
        example = yaml.safe_load(
            (ROOT / "testenv/chapchoo/argocd-example.yaml").read_text(encoding="utf-8")
        )
        self.assertEqual(example["kind"], "Application")
        self.assertEqual(example["spec"]["source"]["path"], "infra/charts/chapchoo")
        self.assertNotIn("syncPolicy", example["spec"])
        self.assertEqual(
            example["spec"]["source"]["helm"]["valuesObject"]["database"][
                "existingSecret"
            ],
            "prereq-postgres",
        )
        self.assertNotIn(
            "password", example["spec"]["source"]["helm"]["valuesObject"]["database"]
        )


if __name__ == "__main__":
    unittest.main()
