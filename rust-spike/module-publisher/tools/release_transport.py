"""Publish an already verified folder to the separate rolling Rust release.

The registry archive is the reader's unit of publication: its signed index and
signatures swap together. Immutable package assets are uploaded before that swap.
This module never uses or creates signing keys.
"""
from pathlib import Path
import hashlib
import shutil
import json
import os
import subprocess
import sys
import zipfile

TAG = "rust-modules"

def publish(stage, repository, run_id, run, existing_names=(), bootstrap=None):
    stage = Path(stage)
    # Build the complete replacement before touching the release.
    archive = stage.parent / "registry.zip"
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_STORED) as output:
        for file in sorted(stage.rglob("*")):
            if file.is_file():
                info=zipfile.ZipInfo(file.relative_to(stage).as_posix(),date_time=(1980,1,1,0,0,0))
                info.external_attr=0o100644 << 16
                output.writestr(info,file.read_bytes())
    for file in sorted((stage / "packages").iterdir()):
        if file.name not in existing_names:
            run(["release", "upload", TAG, str(file), "--repo", repository])
    if bootstrap is not None:
        binary = Path(bootstrap)
        digest = hashlib.sha256(binary.read_bytes()).hexdigest()
        asset = stage.parent / f"bootstrap-linux-{digest}"
        shutil.copyfile(binary, asset)
        if asset.name not in existing_names:
            run(["release", "upload", TAG, str(asset), "--repo", repository])
    # The signed index and its packages travel together in this final asset.
    # gh --clobber may briefly remove the old asset during replacement.
    run(["release", "upload", TAG, str(archive), "--repo", repository, "--clobber"])
    # Older stand-in installers are superseded once the new snapshot is live.
    keep = asset.name if bootstrap is not None else None
    for name in existing_names:
        if name.startswith("bootstrap-linux-") and name != keep:
            run(["release", "delete-asset", TAG, name, "--repo", repository, "--yes"])

def find_release(repository, run=subprocess.run):
    """Return the asset names of the release tagged TAG, or None when none exists.

    `gh release view` can miss an unpublished draft, so the full release list is
    searched too. Any lookup failure raises instead of reading as "absent".
    """
    view = run(["gh","release","view",TAG,"--repo",repository,"--json","assets"],capture_output=True,text=True)
    if view.returncode == 0:
        return [a["name"] for a in json.loads(view.stdout)["assets"]]
    listing = run(["gh","api",f"repos/{repository}/releases","--paginate","--slurp"],capture_output=True,text=True)
    if listing.returncode:
        raise SystemExit("Could not list releases; refusing to create a duplicate draft")
    for page in json.loads(listing.stdout):
        for release in page:
            if release.get("tag_name") == TAG:
                return [a["name"] for a in release.get("assets", [])]
    return None

if __name__ == "__main__":
    if os.environ.get("GITHUB_EVENT_NAME") != "workflow_dispatch":
        raise SystemExit("Rust registry publication requires manual dispatch")
    repository=sys.argv[2]
    existing=find_release(repository)
    if existing is None:
        subprocess.run(["gh","release","create",TAG,"--draft","--repo",repository,"--title","Rust module registry","--notes","Signed Rust module packages and the complete registry snapshot.","--target",os.environ["GITHUB_SHA"]],check=True)
        existing=[]
    publish(Path(sys.argv[1]), repository, sys.argv[3],
            lambda args: subprocess.run(["gh", *args], check=True),existing, Path(sys.argv[4]))

    subprocess.run(["gh", "release", "edit", TAG, "--repo", repository, "--draft=false"], check=True)
