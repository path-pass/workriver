#!/usr/bin/env python3
"""Uploads one archive of the acceptance from root's evidence folder to the run's bucket
(docs/design/next/accept-ec2.md; ec2.sh's collect). Run as root, with the distribution's boto3
(python3-boto3, which ec2.sh's setup step installs to fetch the bundle):

    /usr/bin/python3 -I /opt/accept/machine/upload.py BUCKET RUN ARCHIVE SHA256

ARCHIVE is a bare name `accept-<harness>-<mode>-<run id>.tar.gz` (mode dry, live or signin) in /var/lib/accept/evidence
(where run.sh put root's checked copy); it is opened without following a link, as a regular
file, its SHA-256 compared with the one run.sh printed, and put at `out/RUN/ARCHIVE` with the
bucket's owner expected to be this account. Nothing else is read or sent.
"""

import hashlib
import os
import re
import stat
import sys

import boto3

EVIDENCE = "/var/lib/accept/evidence"


def main():
    bucket, run, name, want = sys.argv[1:5]
    if not re.fullmatch(r"accept-(codex|claude)-(dry|live|signin)-[a-z0-9-]{1,40}\.tar\.gz", name):
        sys.exit("upload: not an archive's name")
    if not re.fullmatch(r"[a-z0-9-]{1,40}", run):
        sys.exit("upload: not a run's name")
    fd = os.open(os.path.join(EVIDENCE, name), os.O_RDONLY | os.O_NOFOLLOW)
    st = os.fstat(fd)
    if not stat.S_ISREG(st.st_mode) or st.st_uid != 0:
        sys.exit("upload: not root's regular file")
    data = b""
    while chunk := os.read(fd, 1 << 20):
        data += chunk
    os.close(fd)
    got = hashlib.sha256(data).hexdigest()
    if got != want:
        sys.exit("upload: the archive changed since run.sh checked it")
    account = boto3.client("sts", region_name="us-east-1").get_caller_identity()["Account"]
    boto3.client("s3", region_name="us-east-1").put_object(
        Bucket=bucket, Key=f"out/{run}/{name}", Body=data, ExpectedBucketOwner=account, ChecksumAlgorithm="SHA256"
    )
    print(f"upload: out/{run}/{name} sha256 {got}")


if __name__ == "__main__":
    main()
