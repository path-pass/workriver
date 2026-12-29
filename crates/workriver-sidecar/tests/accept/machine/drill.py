"""Manager's EC2 drill. One CloudFormation stack owns the whole run."""

import argparse
import base64
import fcntl
import ipaddress
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import time


IMAGE = "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64"


def template(deadline, zone, tag):
    resources = {}

    def add(name, kind, **properties):
        resources[name] = {"Type": "AWS::" + kind, "Properties": properties}
        return {"Ref": name}

    vpc = add("Network", "EC2::VPC", CidrBlock="10.46.0.0/24", EnableDnsSupport=True)
    gateway = add("Gateway", "EC2::InternetGateway")
    add("Attach", "EC2::VPCGatewayAttachment", InternetGatewayId=gateway, VpcId=vpc)
    subnet = add("Subnet", "EC2::Subnet", VpcId=vpc, AvailabilityZone=zone,
                 CidrBlock="10.46.0.0/24", MapPublicIpOnLaunch=True)
    routes = add("Routes", "EC2::RouteTable", VpcId=vpc)
    add("Associate", "EC2::SubnetRouteTableAssociation", RouteTableId=routes, SubnetId=subnet)
    add("Outbound", "EC2::Route", RouteTableId=routes, DestinationCidrBlock="0.0.0.0/0", GatewayId=gateway)
    resources["Outbound"]["DependsOn"] = "Attach"
    group = add("Peers", "EC2::SecurityGroup", VpcId=vpc, GroupDescription="Drill peers only")
    add("SSH", "EC2::SecurityGroupIngress", GroupId=group, SourceSecurityGroupId=group,
        IpProtocol="tcp", FromPort=22, ToPort=22)

    # TheAgent of ec2.sh only. No bundle, model, secret or stack access.
    actions = [
        "ssm:UpdateInstanceInformation",
        "ssmmessages:CreateControlChannel", "ssmmessages:CreateDataChannel",
        "ssmmessages:OpenControlChannel", "ssmmessages:OpenDataChannel",
        "ec2messages:AcknowledgeMessage", "ec2messages:DeleteMessage", "ec2messages:FailMessage",
        "ec2messages:GetEndpoint", "ec2messages:GetMessages", "ec2messages:SendReply",
    ]
    trust = {"Effect": "Allow", "Action": "sts:AssumeRole", "Principal": {"Service": "ec2.amazonaws.com"}}
    policy = {"Effect": "Allow", "Action": actions, "Resource": "*"}
    role = add("Agent", "IAM::Role", AssumeRolePolicyDocument={"Version": "2012-10-17", "Statement": [trust]},
               Policies=[{"PolicyName": "TheAgent", "PolicyDocument": {"Version": "2012-10-17", "Statement": [policy]}}])
    profile = add("Profile", "IAM::InstanceProfile", Roles=[role])

    boot = Path(__file__).with_name("drill_boot.sh").read_text().replace("@DEADLINE@", str(deadline))
    disk = {"VolumeSize": 16, "VolumeType": "gp3", "Encrypted": True, "DeleteOnTermination": True}
    for peer in "ABC":
        add(peer, "EC2::Instance", ImageId={"Ref": "Image"}, InstanceType="c7g.xlarge",
            Tags=[{"Key": "wr-accept", "Value": tag}],
            SubnetId=subnet, SecurityGroupIds=[group], IamInstanceProfile=profile,
            MetadataOptions={"HttpTokens": "required"}, InstanceInitiatedShutdownBehavior="terminate",
            BlockDeviceMappings=[{"DeviceName": "/dev/xvda", "Ebs": disk}], PropagateTagsToVolumeOnCreation=True,
            UserData=base64.b64encode(boot.encode()).decode())
        resources[peer]["DependsOn"] = ["Attach", "Associate", "Outbound", "SSH"]
    image = {"Type": "AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>", "Default": IMAGE}
    return {"Parameters": {"Image": image}, "Resources": resources}


def aws(service, operation, *args, missing=None):
    result = subprocess.run(["aws", service, operation, *args, "--region", "us-east-1", "--output", "json",
                             "--no-cli-pager"], text=True, capture_output=True, timeout=90)
    if result.returncode:
        if missing and f"({missing})" in result.stderr:
            return None
        raise RuntimeError(f"{operation} failed: {result.stderr.strip()}")
    return json.loads(result.stdout or "{}")


def pause(until):
    if time.monotonic() >= until:
        raise RuntimeError("timed out, keep the manifest and run destroy and verify")
    time.sleep(5)


def send(instance, script, until):
    while True:
        result = aws("ssm", "send-command", "--document-name", "AWS-RunShellScript",
                     "--instance-ids", instance, "--parameters", json.dumps({"commands": [script]}),
                     missing="InvalidInstanceId")
        if result:
            break
        pause(until)
    while True:
        call = aws("ssm", "get-command-invocation", "--instance-id", instance,
                   "--command-id", result["Command"]["CommandId"], missing="InvocationDoesNotExist")
        if call and call["Status"] not in ("Pending", "InProgress", "Delayed", "Cancelling"):
            if call["Status"] != "Success" or call["ResponseCode"] != 0:
                raise RuntimeError(f"{instance}: guest setup {call['Status']}")
            return call["StandardOutputContent"]
        pause(until)


def public_keys(instance, deadline, until):
    output = send(instance, f"""set -eu
cloud-init status --wait >/dev/null
systemctl is-enabled --quiet drill-end.timer
systemctl is-active --quiet drill-end.timer
next=$(systemctl show -p NextElapseUSecRealtime --value drill-end.timer)
test "$(date -d "$next" +%s)" = {deadline}
cut -d ' ' -f1,2 /etc/ssh/ssh_host_ed25519_key.pub /home/drill/.ssh/id_ed25519.pub
""", until)
    keys = output.splitlines()
    if len(keys) != 2 or not all(re.fullmatch(r"ssh-ed25519 [A-Za-z0-9+/]{68}", k) for k in keys):
        raise RuntimeError(f"{instance}: expected two Ed25519 public keys")
    return keys


def install(peers, me):
    lines = ["set -eu", "cd /home/drill/.ssh", "umask 077"]
    files = {"authorized_keys": [], "known_hosts": [], "config": [
        "Host *", "    StrictHostKeyChecking yes", "    BatchMode yes", "    IdentitiesOnly yes",
        "    IdentityFile ~/.ssh/id_ed25519", "    UpdateHostKeys no", "    User drill"]}
    for name, peer in peers.items():
        if name != me:
            ip = peer["address"]
            host, user = peer["keys"]
            files["authorized_keys"].append(f'from="{ip}" {user}')
            files["known_hosts"].append(f"{ip} {host}")
            files["config"].extend([f"Host {name}", f"    HostName {ip}"])
    for file, content in files.items():
        lines.extend([f"cat >{file} <<'END'", *content, "END", f"chown drill:drill {file}"])
    return "\n".join(lines)


def tagged(item, tag):
    return {"Key": "wr-accept", "Value": tag} in item["Tags"]


def save(path, data):
    temp = path.with_suffix(".tmp")
    with temp.open("w") as output:
        json.dump(data, output, indent=2)
        output.flush()
        os.fsync(output.fileno())
    temp.replace(path)


def stack(path, data):
    # The unique name survives a lost create reply. Bind once to the immutable
    # stack id. A deleted stack is still readable by id for a while.
    identity = data.get("id", data["name"])
    try:
        result = aws("cloudformation", "describe-stacks", "--stack-name", identity)
    except RuntimeError as error:
        if "(ValidationError)" in str(error) and f"Stack with id {identity} does not exist" in str(error):
            return None
        raise
    item, = result["Stacks"]
    if (item["StackName"] != data["name"] or item["StackId"] != data.get("id", item["StackId"])
            or not tagged(item, data["tag"])):
        raise RuntimeError("wrong stack or tag")
    data["id"] = item["StackId"]
    if data.get("probe"):
        # Cleanup must work even when the permission being tested is missing.
        # A handle's physical id can be a signed URL. Never persist it.
        save(path, data)
        return item["StackStatus"]
    records = aws("cloudformation", "list-stack-resources", "--stack-name", data["id"])
    for entry in records["StackResourceSummaries"]:
        if entry["ResourceStatus"] == "DELETE_SKIPPED":
            raise RuntimeError("resource retained: " + entry["LogicalResourceId"])
        if entry.get("PhysicalResourceId"):
            data["resources"][entry["LogicalResourceId"]] = entry["PhysicalResourceId"]
    save(path, data)
    return item["StackStatus"]


def machines(path, data):
    result = aws("ec2", "describe-instances", "--filters", "Name=tag:wr-accept,Values=" + data["tag"])
    live = {}
    for reservation in result["Reservations"]:
        for machine in reservation["Instances"]:
            if machine["State"]["Name"] == "terminated":
                continue
            instance = machine["InstanceId"]
            live[instance] = machine
            devices = data["devices"].setdefault(instance, {"volumes": [], "interfaces": []})
            # A later read during shutdown can already lack the root disk.
            volumes = {d["Ebs"]["VolumeId"] for d in machine["BlockDeviceMappings"] if "Ebs" in d}
            devices["volumes"] = sorted(volumes.union(devices["volumes"]))
            devices["interfaces"] = [d["NetworkInterfaceId"] for d in machine["NetworkInterfaces"]]
    save(path, data)
    return live


def zone():
    result = aws("ec2", "describe-instance-type-offerings", "--location-type", "availability-zone",
                 "--filters", "Name=instance-type,Values=c7g.xlarge")
    zones = sorted(item["Location"] for item in result["InstanceTypeOfferings"] if item.get("Location"))
    if not zones:
        raise RuntimeError("no availability zone offers c7g.xlarge")
    return zones[0]


def submit(path, data, body, until):
    spec = path.with_name("stack.json")
    spec.write_text(json.dumps(body, indent=2))
    capabilities = [] if data.get("probe") else ["--capabilities", "CAPABILITY_IAM"]
    reply = aws("cloudformation", "create-stack", "--stack-name", data["name"],
                "--client-request-token", data["name"], "--tags", "Key=wr-accept,Value=" + data["tag"],
                "--template-body", "file://" + str(spec), *capabilities,
                "--timeout-in-minutes", "15", "--on-failure", "DELETE")
    data["id"] = reply["StackId"]
    save(path, data)
    while True:
        status = stack(path, data)
        if status == "CREATE_COMPLETE":
            break
        if status != "CREATE_IN_PROGRESS":
            events = aws("cloudformation", "describe-stack-events", "--stack-name", data["id"])
            reasons = [f"{e['LogicalResourceId']}: {e.get('ResourceStatusReason', 'no reason supplied')}"
                       for e in events["StackEvents"] if e["ResourceStatus"] == "CREATE_FAILED"]
            raise RuntimeError("\n".join([f"creation failed: {status}", *reasons]))
        pause(until)


def inspect_peers(path, data, until):
    live = machines(path, data)
    peers = {}
    for name in "ABC":
        instance = data["resources"][name]
        if instance not in live:
            raise RuntimeError(f"{name}: missing live instance {instance}")
        machine = live[instance]
        if not any(d.get("Ebs", {}).get("VolumeId") for d in machine["BlockDeviceMappings"]):
            raise RuntimeError(f"{name}: missing root disk")
        behavior = aws("ec2", "describe-instance-attribute", "--instance-id", instance,
                       "--attribute", "instanceInitiatedShutdownBehavior")
        if (behavior["InstanceInitiatedShutdownBehavior"]["Value"] != "terminate"
                or machine["VpcId"] != data["resources"]["Network"]
                or not all(d["Ebs"]["DeleteOnTermination"] for d in machine["BlockDeviceMappings"])):
            raise RuntimeError(f"{name}: unexpected network or shutdown settings")
        address = str(ipaddress.IPv4Address(machine["PrivateIpAddress"]))
        peers[name] = {"address": address, "keys": public_keys(instance, data["deadline"], until)}
    if len({k for peer in peers.values() for k in peer["keys"]}) != 6:
        raise RuntimeError("repeated public key")
    return peers


def create(path, data):
    until = time.monotonic() + 1200
    submit(path, data, template(data["deadline"], data["zone"], data["tag"]), until)
    peers = data["peers"] = inspect_peers(path, data, until)
    save(path, data)
    for name in peers:
        send(data["resources"][name], install(peers, name), until)
    for name in peers:
        commands = [f"runuser -u drill -- ssh -o ConnectTimeout=10 {peer} true" for peer in peers if peer != name]
        send(data["resources"][name], "\n".join(["set -eu", *commands]), until)
    print("Ready. UTC termination:", time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime(data["deadline"])))


def destroy(path, data):
    until = time.monotonic() + 1200
    status = stack(path, data)
    if status not in (None, "DELETE_COMPLETE", "DELETE_IN_PROGRESS"):
        if not data.get("probe"):
            machines(path, data)
        aws("cloudformation", "delete-stack", "--stack-name", data["id"])
        status = stack(path, data)
    while status not in (None, "DELETE_COMPLETE"):
        if status == "DELETE_FAILED":
            raise RuntimeError("stack deletion failed, inspect the stack and retry destroy")
        pause(until)
        status = stack(path, data)


def verify(path, data):
    status = stack(path, data)
    if status not in (None, "DELETE_COMPLETE"):
        raise RuntimeError("stack remains: " + status)
    if data.get("probe"):
        print("Probe deleted:", data["name"])
        return
    if machines(path, data):
        raise RuntimeError("instances remain")
    tag = "Name=tag:wr-accept,Values=" + data["tag"]
    ids = data["resources"]
    volumes = sorted({v for devices in data["devices"].values() for v in devices["volumes"]})
    if volumes and aws("ec2", "describe-volumes", "--filters", "Name=volume-id,Values=" + ",".join(volumes))["Volumes"]:
        raise RuntimeError("Volumes remain (recorded ids)")
    for operation, key in [("describe-volumes", "Volumes"), ("describe-vpcs", "Vpcs"),
                           ("describe-internet-gateways", "InternetGateways"),
                           ("describe-network-interfaces", "NetworkInterfaces")]:
        match = tag
        if key == "NetworkInterfaces" and "Network" in ids:
            match = "Name=vpc-id,Values=" + ids["Network"]
        if aws("ec2", operation, "--filters", match)[key]:
            raise RuntimeError(key + " remain")
    for key, kind in [("Agent", "role"), ("Profile", "instance-profile")]:
        if key in ids and aws("iam", "get-" + kind, "--" + kind + "-name", ids[key], missing="NoSuchEntity") is not None:
            raise RuntimeError(kind + " remains")
    print("Verified clean:", data["name"])


def new_run(account):
    run = time.strftime("%Y%m%d", time.gmtime()) + "-" + secrets.token_hex(3)
    tag = run + "." + secrets.token_hex(16)
    return {"name": "wr-accept-" + tag.replace(".", "-"), "tag": tag, "account": account}


def preflight(work, account):
    try:
        quota = aws("service-quotas", "get-service-quota", "--service-code", "ec2",
                    "--quota-code", "L-1216C47A")["Quota"]["Value"]
        if not isinstance(quota, (float, int)):
            raise ValueError("missing quota value")
    except (RuntimeError, KeyError, ValueError, subprocess.TimeoutExpired) as error:
        raise RuntimeError(f"On-Demand Standard vCPU quota not found: {error}") from error
    if quota < 12:
        raise RuntimeError(f"On-Demand Standard vCPU quota is {quota}, need 12")
    location = zone()
    image = aws("ssm", "get-parameter", "--name", IMAGE).get("Parameter", {}).get("Value")
    if not image or not re.fullmatch(r"ami-[0-9a-f]+", image):
        raise RuntimeError(f"no AMI in {IMAGE}")
    data = new_run(account)
    data["probe"] = True
    folder = work.with_name(work.name + ".probe-" + data["tag"].split(".")[1])
    folder.mkdir()
    path = folder / "manifest.json"
    save(path, data)
    print("Preflight recovery folder:", folder, flush=True)
    try:
        submit(path, data, {"Resources": {"Probe": {"Type": "AWS::CloudFormation::WaitConditionHandle"}}},
               time.monotonic() + 300)
        records = aws("cloudformation", "list-stack-resources", "--stack-name", data["id"])
        if not any(r["LogicalResourceId"] == "Probe" for r in records["StackResourceSummaries"]):
            raise RuntimeError("list-stack-resources did not return Probe")
    finally:
        # A cleanup failure must not hide the permission that failed first.
        original = sys.exc_info()[1]
        try:
            destroy(path, data)
            verify(path, data)
        except Exception as error:
            first = f"{original}\n" if original else ""
            raise RuntimeError(f"{first}{error}\nRun destroy and verify on {folder}") from error
    print(f"Preflight passed. Standard vCPU quota {quota}, c7g.xlarge in {location}, AMI {image}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("action", choices=["preflight", "create", "check", "destroy", "verify"])
    args = parser.parse_args()
    os.umask(0o077)
    work = args.work.resolve()
    if args.action == "preflight":
        preflight(work, aws("sts", "get-caller-identity")["Account"])
        return
    if args.action == "create":
        location = zone()
        work.mkdir()
    path = work / "manifest.json"
    with (work / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        account = aws("sts", "get-caller-identity")["Account"]
        if args.action == "create":
            data = new_run(account)
            data.update(zone=location, deadline=int(time.time()) + 10800, resources={}, devices={})
            save(path, data)
            try:
                create(path, data)
            except (Exception, KeyboardInterrupt) as error:
                raise RuntimeError(f"{str(error) or 'interrupted'}\nMachines may still be running. "
                                   "Run destroy and verify now.") from error
        else:
            data = json.loads(path.read_text())
            if account != data["account"]:
                raise RuntimeError("another account")
            if args.action == "check":
                if stack(path, data) != "CREATE_COMPLETE" or not data.get("peers"):
                    raise RuntimeError("no completed drill")
                if inspect_peers(path, data, time.monotonic() + 300) != data["peers"]:
                    raise RuntimeError("peer address or key changed")
                print("Checked termination and original deadline on A, B and C")
            elif args.action == "destroy":
                destroy(path, data)
            else:
                verify(path, data)


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, ValueError, KeyError, subprocess.TimeoutExpired) as error:
        sys.exit(f"drill: {error}")
