"""Run with python3 -I -B. Only the stand-in and Python are on the driver's PATH."""

import base64
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

HERE = Path(__file__).resolve().parent


class Drill(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.home = Path(temporary.name)
        bin_dir = self.home / "bin"
        bin_dir.mkdir()
        for name in ("aws", "drill_cloud.py"):
            shutil.copy(HERE / "__fixtures__" / name, bin_dir)
        (bin_dir / "aws").chmod(0o700)
        (bin_dir / "python3").symlink_to(sys.executable)
        self.env = {"HOME": str(self.home), "PATH": str(bin_dir), "FAKE_DRILL": "1",
                    "FAKE_AWS_LOG": str(self.home / "log"), "PYTHONDONTWRITEBYTECODE": "1"}
        self.select("run")

    def select(self, label):
        self.work = self.home / label
        self.manifest = self.work / "manifest.json"
        self.cloud = self.home / (label + ".json")
        self.env["FAKE_AWS_STATE"] = str(self.cloud)

    def call(self, action, error=None, **options):
        proc = subprocess.run([sys.executable, "-I", "-B", HERE / "drill.py", self.work, action],
                              capture_output=True, text=True, timeout=30, env={**self.env, **options})
        if error:
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn(error, proc.stderr)
            self.assertNotIn("Ready", proc.stdout)
            if action == "create" and self.manifest.exists() and error != "File exists":
                self.assertIn("destroy", proc.stderr)
                self.assertIn("verify", proc.stderr)
        else:
            self.assertEqual(proc.returncode, 0, proc.stderr)
            if action == "verify":
                self.assertIn("Verified clean", proc.stdout)
        return proc

    def clean(self):
        self.call("destroy")
        self.call("verify")
        state = json.loads(self.cloud.read_text())
        self.assertEqual(state["owned"], {})
        self.assertEqual(state["instances"], {})

    def test_run(self):
        before = int(time.time())
        self.call("create")
        data = json.loads(self.manifest.read_text())
        self.assertTrue(before + 10800 <= data["deadline"] <= int(time.time()) + 10800)
        state = json.loads(self.cloud.read_text())
        self.assertEqual(data["resources"], state["owned"])
        resources = state["spec"]["Resources"]
        self.assertEqual([k for k, r in resources.items() if r["Type"] == "AWS::EC2::Instance"], list("ABC"))
        ingress = [r["Properties"] for r in resources.values() if r["Type"] == "AWS::EC2::SecurityGroupIngress"]
        self.assertEqual(ingress, [{"SourceSecurityGroupId": {"Ref": "Peers"}, "GroupId": {"Ref": "Peers"},
                                    "IpProtocol": "tcp", "FromPort": 22, "ToPort": 22}])
        self.assertNotIn("SecurityGroupIngress", resources["Peers"]["Properties"])
        self.assertEqual(resources["Peers"]["Properties"]["VpcId"], {"Ref": "Network"})
        self.assertEqual(len(state["commands"]), 9)
        for name in "ABC":
            machine = resources[name]["Properties"]
            self.assertEqual(machine["SecurityGroupIds"], [{"Ref": "Peers"}])
            self.assertEqual(machine["InstanceInitiatedShutdownBehavior"], "terminate")
            self.assertNotIn("KeyName", machine)
            self.assertEqual(data["devices"]["id-" + name], {"volumes": ["vol-" + name], "interfaces": ["eni-" + name]})
            boot = base64.b64decode(machine["UserData"]).decode()
            self.assertIn("deadline=" + str(data["deadline"]), boot)
            self.assertIn("OnCalendar=$when", boot)
            self.assertIn("Persistent=true", boot)
            self.assertIn("systemctl enable --now drill-end.timer", boot)
            self.assertIn("Unit=poweroff.target", boot)
            check, install, connect = [text for host, text in state["commands"].values() if host == "id-" + name]
            self.assertIn("NextElapseUSecRealtime", check)
            self.assertIn(str(data["deadline"]), check)
            self.assertIn("StrictHostKeyChecking yes", install)
            self.assertEqual(install.count("ssh-ed25519 "), 4)
            for peer in set("ABC") - {name}:
                self.assertIn("runuser -u drill -- ssh", connect)
                self.assertIn(f" {peer} true", connect)
                ip = data["peers"][peer]["address"]
                self.assertIn(f'{ip} ssh-ed25519 ' + peer * 68, install)
                self.assertIn(f'from="{ip}" ssh-ed25519 ' + peer.lower() * 68, install)
            for script in (boot, check, install, connect):
                subprocess.run(["bash", "-n"], input=script, text=True, check=True)
        self.call("create", "File exists")
        self.call("verify", "stack remains")
        self.clean()
        self.clean()

    def test_every_resource_with_no_create_receipt(self):
        self.call("create")
        names = list(json.loads(self.cloud.read_text())["spec"]["Resources"])
        self.clean()
        for index, name in enumerate(names):
            with self.subTest(resource=name):
                self.select(name)
                self.call("create", "ConnectionClosed", FAKE_LOST="cloudformation create-stack", CUT_AFTER=name)
                self.assertNotIn("id", json.loads(self.manifest.read_text()))
                self.assertEqual(list(json.loads(self.cloud.read_text())["owned"]), names[:index + 1])
                self.clean()
                self.assertEqual(list(json.loads(self.manifest.read_text())["resources"]), names[:index + 1])

    def test_each_guest_step(self):
        for n in range(1, 10):
            with self.subTest(command=n):
                self.select(str(n))
                self.call("create", "guest setup Failed", BREAK_COMMAND=str(n))
                self.assertEqual(len(json.loads(self.cloud.read_text())["commands"]), n)
                self.clean()

    def test_no_stack(self):
        self.call("create", "Denied", FAKE_FAIL="cloudformation create-stack=Denied")
        self.call("destroy")
        self.call("verify")

    def test_guards_and_recovery(self):
        self.call("create", "shutdown settings", BEHAVIOR="stop")
        original = self.manifest.read_text()
        for field, error in (("account", "another account"), ("tag", "wrong stack or tag")):
            self.manifest.write_text(json.dumps({**json.loads(original), field: "other"}))
            self.call("destroy", error)
        self.manifest.write_text(original)
        self.call("destroy", "Denied", FAKE_FAIL="cloudformation describe-stacks=Denied")
        self.assertTrue(json.loads(self.cloud.read_text())["owned"])
        self.call("destroy", "ConnectionClosed", FAKE_LOST="cloudformation delete-stack")
        self.clean()
        self.call("verify", "Denied", FAKE_FAIL="iam get-role=Denied")
        state = json.loads(self.cloud.read_text())
        for key in ("Volumes", "NetworkInterfaces", "Vpcs", "InternetGateways"):
            item = {"Tags": state["stack"]["Tags"], "VpcId": "id-Network", "VolumeId": "vol-extra"}
            self.cloud.write_text(json.dumps({**state, key: [item]}))
            self.call("verify", key + " remain")

    def test_recorded_disk_without_tag(self):
        self.call("create")
        state = json.loads(self.cloud.read_text())
        state["instances"]["id-A"]["BlockDeviceMappings"] = []
        self.cloud.write_text(json.dumps(state))
        self.clean()
        state = json.loads(self.cloud.read_text())
        self.cloud.write_text(json.dumps({**state, "Volumes": [{"VolumeId": "vol-other"}]}))
        self.call("verify")
        self.cloud.write_text(json.dumps({**state, "Volumes": [{"VolumeId": "vol-A"}]}))
        self.call("verify", "Volumes remain")

    def test_missing_disk_blocks_readiness_but_not_cleanup(self):
        self.call("create", "A: missing root disk", MISSING_DISK="A")
        self.clean()

    def test_zone_and_tags(self):
        self.call("create", ZONES="us-east-1e")
        state = json.loads(self.cloud.read_text())
        resources = state["spec"]["Resources"]
        self.assertEqual(resources["Subnet"]["Properties"].get("AvailabilityZone"), "us-east-1e")
        for name in "ABC":
            self.assertEqual(resources[name]["Properties"]["Tags"], state["stack"]["Tags"])
            self.assertTrue(resources[name]["Properties"]["PropagateTagsToVolumeOnCreation"])
        self.assertNotIn("get-service-quota", (self.home / "log").read_text())

    def test_no_zone(self):
        self.call("create", "c7g.xlarge", ZONES="")
        self.assertNotIn("create-stack", (self.home / "log").read_text())

    def test_check_after_restart(self):
        self.call("create")
        deadline = json.loads(self.manifest.read_text())["deadline"]
        before = len(json.loads(self.cloud.read_text())["commands"])
        self.call("check")
        state = json.loads(self.cloud.read_text())
        checks = list(state["commands"].values())[before:]
        self.assertEqual(sorted(peer for peer, _ in checks), ["id-A", "id-B", "id-C"])
        for _, command in checks:
            self.assertIn(str(deadline), command)
            self.assertIn("NextElapseUSecRealtime", command)
        self.call("check", "shutdown settings", BEHAVIOR="stop")
        self.call("check", "guest setup Failed", BREAK_COMMAND=str(before + 4))
        del state["instances"]["id-A"]
        self.cloud.write_text(json.dumps(state))
        self.call("check", "A: missing")

    def test_failure_reasons(self):
        result = self.call("create", "quota reached", STACK_FAILURE="yes")
        self.assertIn("no capacity", result.stderr)

    def test_preflight(self):
        self.call("preflight")
        state = json.loads(self.cloud.read_text())
        self.assertEqual([r["Type"] for r in state["spec"]["Resources"].values()],
                         ["AWS::CloudFormation::WaitConditionHandle"])
        self.assertEqual(state["stack"]["StackStatus"], "DELETE_COMPLETE")
        log = (self.home / "log").read_text()
        for op in ("list-stack-resources", "get-service-quota", "get-parameter", "describe-instance-type-offerings"):
            self.assertIn(op, log)
        self.call("create")

    def test_preflight_refusals(self):
        for name, why, options in [
            ("quota", "12", {"QUOTA": "11"}),
            ("unknown", "not found", {"FAKE_FAIL": "service-quotas get-service-quota=Denied"}),
            ("zone", "c7g.xlarge", {"ZONES": ""}),
            ("image", "AMI", {"IMAGE": ""}),
            ("read", "get-parameter", {"FAKE_FAIL": "ssm get-parameter=Denied"}),
            ("create", "create-stack", {"FAKE_FAIL": "cloudformation create-stack=Denied"}),
            ("list", "list-stack-resources", {"FAKE_FAIL": "cloudformation list-stack-resources=Denied"}),
            ("delete", "delete-stack", {"FAKE_FAIL": "cloudformation delete-stack=Denied"}),
            ("lost", "ConnectionClosed", {"FAKE_LOST": "cloudformation create-stack"}),
        ]:
            with self.subTest(name=name):
                self.select(name)
                result = self.call("preflight", why, **options)
                self.assertNotIn("Preflight passed", result.stdout)
                state = json.loads(self.cloud.read_text())
                if name == "delete":
                    self.assertTrue(state["owned"])
                    self.work, = self.home.glob("delete.probe-*")
                    self.assertIn(str(self.work), result.stderr)
                    self.call("destroy")
                    self.assertEqual(json.loads(self.cloud.read_text())["stack"]["StackStatus"], "DELETE_COMPLETE")
                else:
                    self.assertFalse(state.get("owned"))

    def test_preflight_preserves_both_permission_errors(self):
        result = self.call("preflight", "list-stack-resources",
                           FAKE_FAIL="cloudformation list-stack-resources=Denied,cloudformation delete-stack=Denied")
        self.assertIn("delete-stack", result.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)
