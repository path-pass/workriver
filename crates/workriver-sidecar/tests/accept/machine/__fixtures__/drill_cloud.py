"""JSON replies for the three-machine branch of the AWS stand-in."""

import json
import os
from pathlib import Path


def respond(state, service, op, args, account, err):
    assert args["region"] == "us-east-1" and args["output"] == "json"
    if service == "sts" and op == "get-caller-identity":
        return {"Account": account}
    if service == "cloudformation" and op == "create-stack":
        assert args["on-failure"] == "DELETE" and args["capabilities"] == "CAPABILITY_IAM"
        name = args["stack-name"]
        assert name == args["client-request-token"]
        tag = args["tags"].split("Key=wr-accept,Value=")[1]
        state["stack"] = {"StackName": name, "StackId": "arn:example:" + name,
                          "Tags": [{"Key": "wr-accept", "Value": tag}], "StackStatus": "CREATE_COMPLETE"}
        spec = json.loads(Path(args["template-body"][7:]).read_text())
        state["spec"] = spec
        state["owned"] = {}
        for logical, item in spec["Resources"].items():
            physical = "id-" + logical
            state["owned"][logical] = physical
            if item["Type"] == "AWS::EC2::Instance":
                state["instances"][physical] = {
                    "InstanceId": physical, "State": {"Name": "running"}, "VpcId": "id-Network",
                    "PrivateIpAddress": "10.46.0." + str(ord(logical)),
                    "BlockDeviceMappings": [{"Ebs": {"VolumeId": "vol-" + logical, "DeleteOnTermination": True}}],
                    "NetworkInterfaces": [{"NetworkInterfaceId": "eni-" + logical}],
                }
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
        if stack:
            tag = "Name=tag:wr-accept,Values=" + stack["Tags"][0]["Value"]
            assert args["filters"] == ("Name=vpc-id,Values=id-Network" if op == "describe-network-interfaces" else tag)
        if op == "describe-instances":
            return {"Reservations": [{"Instances": list(state["instances"].values())}]}
        key = {"describe-volumes": "Volumes", "describe-vpcs": "Vpcs",
               "describe-internet-gateways": "InternetGateways", "describe-network-interfaces": "NetworkInterfaces"}[op]
        return {key: state.get(key, [])}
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
