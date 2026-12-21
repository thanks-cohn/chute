"""Copy cargo dependency notices and license files into the distribution."""
import json
from pathlib import Path
import shutil
import sys

bundle = Path(sys.argv[1])
metadata = json.load(sys.stdin)
resolved = {node["id"] for node in metadata["resolve"]["nodes"]}
index = []
for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
    if package["id"] not in resolved or package["id"] in metadata["workspace_members"]:
        continue
    source = Path(package["manifest_path"]).parent
    leaf = f'{package["name"]}-{package["version"]}'
    destination = bundle / "licenses" / leaf
    files = [
        file for file in source.iterdir() if file.is_file()
        and file.name.lower().startswith(("license", "copying", "notice", "unlicense", "copyright", "legal"))
    ]
    for file in sorted(files):
        destination.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(file, destination / file.name)
    index.append(f'{leaf}\t{package["license"] or package["license_file"] or "see upstream"}\t{package["repository"] or "https://crates.io/crates/" + package["name"]}')
(bundle / "DEPENDENCIES.tsv").write_text("package\tlicense\tupstream\n" + "\n".join(index) + "\n")
