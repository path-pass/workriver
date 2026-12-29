"""JSON replies for the three-machine branch of the AWS stand-in."""

import json
import os
from pathlib import Path


def respond(state, service, op, args, account, err):
    assert args["region"] == "us-east-1" and args["output"] == "json"
    if service == "sts" and op == "get-caller-identity":
        return {"Account": account}
    if service == "service-quotas" and op == "get-service-quota":
        assert args["service-code"] == "ec2" and args["quota-code"] == "L-1216C47A"
        return {"Quota": {"Value": int(os.getenv("QUOTA", "12"))}}
    if service == "ssm" and op == "get-parameter":
        assert args["name"] == "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64"
        return {"Parameter": {"Value": os.getenv("IMAGE", "ami-0123456789abcdef0")}}
    if service == "ec2" and op == "describe-instance-type-offerings":
        assert args["location-type"] == "availability-zone" and args["filters"] == "Name=instance-type,Values=c7g.xlarge"
        return {"InstanceTypeOfferings": [{"InstanceType": "c7g.xlarge", "Location": zone}
                                          for zone in os.getenv("ZONES", "us-east-1d").split()]}
    if service == "cloudformation" and op == "create-stack":
        assert args["on-failure"] == "DELETE"
        name = args["stack-name"]
        assert name == args["client-request-token"]
        tag = args["tags"].split("Key=wr-accept,Value=")[1]
        state["stack"] = {"StackName": name, "StackId": "arn:example:" + name,
                          "Tags": [{"Key": "wr-accept", "Value": tag}], "StackStatus": "CREATE_COMPLETE"}
        spec = json.loads(Path(args["template-body"][7:]).read_text())
        state["spec"] = spec
        if "Parameters" in spec:
            assert args["capabilities"] == "CAPABILITY_IAM"
        if os.getenv("STACK_FAILURE"):
            state["stack"]["StackStatus"] = "DELETE_IN_PROGRESS"
        state["owned"] = {}
        for logical, item in spec["Resources"].items():
            physical = "id-" + logical
            state["owned"][logical] = physical
            if item["Type"] == "AWS::EC2::Instance":
                state["instances"][physical] = {
                    "InstanceId": physical, "State": {"Name": "running"}, "VpcId": "id-Network",
                    "Tags": state["stack"]["Tags"],
                    "PrivateIpAddress": "10.46.0." + str(ord(logical)),
                    "BlockDeviceMappings": [{"Ebs": {"VolumeId": "vol-" + logical, "DeleteOnTermination": True}}],
                    "NetworkInterfaces": [{"NetworkInterfaceId": "eni-" + logical}],
                }
                if logical == os.getenv("MISSING_DISK"):
                    state["instances"][physical]["BlockDeviceMappings"] = []
            if logical == os.getenv("CUT_AFTER"):
                state["stack"]["StackStatus"] = "CREATE_IN_PROGRESS"
                break
        return {"StackId": state["stack"]["StackId"]}

    stack = state.get("stack")
    if service == "cloudformation":
        if not stack:
            err("ValidationError) Stack with id " + args["stack-name"] + " does not exist")
        assert args["stack-name"] in (stack["StackId"], stack["StackName"])
        if op == "describe-stacks":
            return {"Stacks": [stack]}
        if op == "describe-stack-events":
            return {"StackEvents": [
                {"ResourceStatus": "CREATE_FAILED", "LogicalResourceId": "A", "ResourceStatusReason": "quota reached"},
                {"ResourceStatus": "CREATE_FAILED", "LogicalResourceId": "B", "ResourceStatusReason": "no capacity"}]}
        if op == "list-stack-resources":
            return {"StackResourceSummaries": [
                {"LogicalResourceId": name, "PhysicalResourceId": physical, "ResourceStatus": "CREATE_COMPLETE"}
                for name, physical in state["owned"].items()]}
        if op == "delete-stack":
            assert args["stack-name"] == stack["StackId"]
            state["owned"].clear()
            state["instances"].clear()
            stack["StackStatus"] = "DELETE_COMPLETE"
            return None

    if service == "iam" and op in ("get-role", "get-instance-profile"):
        assert list(args.values())[0] not in state["owned"].values()
        err("NoSuchEntity")
    if service == "ec2":
        if op == "describe-instance-attribute":
            assert args["attribute"] == "instanceInitiatedShutdownBehavior"
            return {"InstanceInitiatedShutdownBehavior": {"Value": os.getenv("BEHAVIOR", "terminate")}}
        field, values = args["filters"].split(",Values=")

        def matches(item):
            if field == "Name=tag:wr-accept":
                return {"Key": "wr-accept", "Value": values} in item.get("Tags", [])
            key = {"Name=volume-id": "VolumeId", "Name=vpc-id": "VpcId"}[field]
            return item[key] in values.split(",")

        if op == "describe-instances":
            return {"Reservations": [{"Instances": [i for i in state["instances"].values() if matches(i)]}]}
        key = {"describe-volumes": "Volumes", "describe-vpcs": "Vpcs",
               "describe-internet-gateways": "InternetGateways", "describe-network-interfaces": "NetworkInterfaces"}[op]
        return {key: [i for i in state.get(key, []) if matches(i)]}
    if service == "ssm":
        commands = state["commands"]
        if op == "send-command":
            peer = args["instance-ids"]
            assert peer in state["instances"]
            number = str(len(commands) + 1)
            commands[number] = [peer, json.loads(args["parameters"])["commands"][0]]
            return {"Command": {"CommandId": number}}
        if op == "get-command-invocation":
            peer, command = commands[args["command-id"]]
            assert peer == args["instance-id"]
            output = ""
            if "cloud-init" in command:
                output = "".join("ssh-ed25519 " + c * 68 + "\n" for c in (peer[-1], peer[-1].lower()))
            failed = args["command-id"] == os.getenv("BREAK_COMMAND")
            return {"Status": "Failed" if failed else "Success", "ResponseCode": int(failed),
                    "StandardOutputContent": output}
    raise AssertionError((service, op))
