import ctypes
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import re
from shutil import copyfileobj
import stat
import sys
import tarfile
from typing import NamedTuple
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, build_opener


TOOL = "armada-proton"
ARCHIVE = TOOL + ".tar.gz"
LATEST = "https://api.github.com/repos/armada-os/armada-proton/releases/latest"
DOWNLOAD = "https://github.com/armada-os/armada-proton/releases/download"
MAX_UNPACKED = 4 << 30
MAX_MEMBERS = 50_000


class ReleaseRedirects(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        url = urlsplit(newurl)
        if url.scheme != "https" or url.netloc not in (
            "release-assets.githubusercontent.com", "objects.githubusercontent.com"
        ):
            fp.close()
            raise ValueError("Unexpected GitHub release redirect")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


class Asset(NamedTuple):
    url: str
    size: int
    digest: str | None


def release_asset(release, name, limit):
    matches = [item for item in release["assets"] if item["name"] == name]
    if len(matches) != 1:
        raise ValueError(f"Expected one release asset named {name}")
    item = matches[0]
    url = f"{DOWNLOAD}/{release['tag_name']}/{name}"
    size = item["size"]
    if item["browser_download_url"] != url or type(size) is not int or not 0 < size <= limit:
        raise ValueError(f"Invalid release URL or size for {name}")
    return Asset(url, size, item.get("digest"))


def download(http, asset, output, progress=False):
    digest = sha256()
    received = percent = 0
    with http.open(asset.url, timeout=60) as response:
        while chunk := response.read(min(1 << 20, asset.size - received + 1)):
            received += len(chunk)
            if received > asset.size:
                raise ValueError("Release download exceeds its advertised size")
            output.write(chunk)
            digest.update(chunk)
            current = received * 100 // asset.size
            if progress and current != percent:
                percent = current
                print(f"download {percent}", flush=True)
    if received != asset.size:
        raise ValueError("Incomplete release download")
    return digest.hexdigest()


def fetch(archive):
    http = build_opener(ReleaseRedirects)
    with http.open(LATEST, timeout=30) as response:
        metadata = response.read((1 << 20) + 1)
    if len(metadata) > 1 << 20:
        raise ValueError("Release metadata too large")
    release = json.loads(metadata)
    tag = release["tag_name"]
    if (not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.+_-]{0,127}", tag)
            or release.get("draft") or release.get("prerelease")):
        raise ValueError("Invalid Armada Proton release")
    package = release_asset(release, ARCHIVE, 1 << 30)
    checksum = release_asset(release, ARCHIVE + ".sha256", 4096)
    sums = BytesIO()
    sums_hash = download(http, checksum, sums)
    with archive.open("xb") as output:
        archive_hash = download(http, package, output, progress=True)
    print("verify", flush=True)
    if (sums.getvalue().split() != [archive_hash.encode(), ARCHIVE.encode()]
            or package.digest not in (None, "sha256:" + archive_hash)
            or checksum.digest not in (None, "sha256:" + sums_hash)):
        raise ValueError("Armada Proton checksum mismatch")
    return tag


def extract(archive, root):
    root.mkdir()
    root = root.resolve()
    total = 0
    links = []
    with tarfile.open(archive, "r:gz") as tar:
        for index, member in enumerate(tar):
            total += member.size
            if index >= MAX_MEMBERS or member.size < 0 or total > MAX_UNPACKED:
                raise ValueError("Armada Proton archive exceeds extraction limits")
            name = Path(member.name)
            if not name.is_relative_to(TOOL) or ".." in name.parts:
                raise ValueError("Unexpected archive path")
            relative = name.relative_to(TOOL)
            path = root / relative
            if member.isdir():
                path.mkdir(parents=True, exist_ok=True)
                continue
            path.parent.mkdir(parents=True, exist_ok=True)
            if member.issym():
                target = Path(member.linkname)
                if (target.is_absolute() or os.path.normpath(target) != member.linkname
                        or target.parts.count("..") > len(relative.parent.parts)):
                    raise ValueError("Unsafe link in Armada Proton archive")
                links.append((path, target))
            elif member.type in (tarfile.REGTYPE, tarfile.AREGTYPE) and member.sparse is None:
                with tar.extractfile(member) as source, path.open("xb") as output:
                    copyfileobj(source, output, 1 << 20)
                path.chmod(0o755 if member.mode & 0o100 else 0o644)
            else:
                raise ValueError("Unsupported archive entry")
    create_internal_links(root, links)


def create_internal_links(root, links):
    for path, target in links:
        path.symlink_to(target)
    for path, _ in links:
        if not path.resolve(strict=True).is_relative_to(root):
            raise ValueError("Archive link escapes the Proton directory")


def read_metadata(path):
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 65536:
        raise ValueError(f"Missing or invalid {path.name}")
    return path.read_text(encoding="utf-8").strip()


def vdf(path, *sections):
    text = re.sub(r"//.*", "", read_metadata(path)).strip()
    for section in sections:
        block = re.fullmatch(r'"([^"\n]+)"\s*\{(.*)\}', text, re.DOTALL)
        if not block or (section and block[1] != section):
            raise ValueError(f"Unexpected section in {path.name}")
        text = block[2].strip()
    fields = {}
    while text:
        pair = re.match(r'"(\w+)"\s+"([^"\\\r\n]*)"', text)
        if not pair or pair[1] in fields:
            raise ValueError(f"Malformed {path.name}")
        fields[pair[1]] = pair[2]
        text = text[pair.end():].lstrip()
    return fields


def prepare(root, tag):
    proton = root / "proton"
    if (proton.is_symlink() or not proton.is_file() or not proton.stat().st_size
            or not os.access(proton, os.X_OK)):
        raise ValueError("Release is missing the Proton executable")
    version = read_metadata(root / "version")
    if not re.fullmatch(r"[0-9]+ \S*armada-" + re.escape(tag.removeprefix("v")), version):
        raise ValueError("Armada Proton version does not match the release")
    manifest = vdf(root / "toolmanifest.vdf", "manifest")
    if manifest.get("commandline") != "/proton %verb%" or manifest.get("require_tool_appid") != "4185400":
        raise ValueError("Unexpected Armada Proton tool manifest")
    path = root / "compatibilitytool.vdf"
    tool = vdf(path, "compatibilitytools", "compat_tools", None)
    if (tool.get("install_path") != "." or tool.get("from_oslist") != "windows"
            or tool.get("to_oslist") != "linux"):
        raise ValueError("Expected a Windows to Linux compatibility tool")
    display = tool.get("display_name") or TOOL
    path.write_text(f'''"compatibilitytools"
{{
  "compat_tools"
  {{
    "{TOOL}"
    {{
      "install_path" "."
      "display_name" "{display}"
      "from_oslist" "windows"
      "to_oslist" "linux"
    }}
  }}
}}
''', encoding="utf-8")


def install(steam, staging):
    target = steam / "compatibilitytools.d" / TOOL
    info = staging.lstat()
    if (not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077
            or not staging.parent.samefile(target.parent) or any(staging.iterdir())):
        raise ValueError("Expected an empty private staging directory in compatibilitytools.d")
    if os.path.lexists(target):
        raise FileExistsError("The armada-proton folder already exists. Check it in Steam’s compatibility tools folder before trying again.")
    archive = staging / ARCHIVE
    root = staging / TOOL
    print("download 0", flush=True)
    tag = fetch(archive)
    print("extract", flush=True)
    extract(archive, root)
    prepare(root, tag)
    print("publish", flush=True)
    at_fdcwd, rename_noreplace = -100, 1
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.renameat2(at_fdcwd, os.fsencode(root), at_fdcwd, os.fsencode(target), rename_noreplace):
        raise OSError(f"Could not install Armada Proton. {os.strerror(ctypes.get_errno())}")


def main(args):
    if len(args) != 2:
        print("Usage: install.py STEAM_DIRECTORY STAGING_DIRECTORY", file=sys.stderr)
        return 1
    try:
        install(Path(args[0]), Path(args[1]))
        return 0
    except HTTPError as error:
        message = f"GitHub returned HTTP {error.code}. Try again later."
    except (URLError, TimeoutError, ConnectionError):
        message = "Could not reach GitHub. Check your connection and try again."
    except Exception as error:
        message = " ".join(str(error).split())[:200] or "Armada Proton installation failed"
    print(message, file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
