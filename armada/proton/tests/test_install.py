from contextlib import redirect_stderr, redirect_stdout
from email.message import Message
from hashlib import sha256
from io import BytesIO, StringIO
import json
import os
from pathlib import Path
import sys
import tarfile
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from urllib.response import addinfourl

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import install


LATEST = "https://api.github.com/repos/armada-os/armada-proton/releases/latest"
URL = "https://github.com/armada-os/armada-proton/releases/download/v11.0/armada-proton.tar.gz"
FILES = {
    "proton": b"#!/bin/sh\nexit 0\n",
    "version": b"1797118557 experimental-11.0-armada-11.0\n",
    "toolmanifest.vdf": b'''"manifest" {
        "version" "2"
        "commandline" "/proton %verb%"
        "require_tool_appid" "4185400"
    }''',
    "compatibilitytool.vdf": b'''"compatibilitytools" {
        "compat_tools" {
            "armada-proton-11.0" // Release-specific ID
            {
                "install_path" "."
                "display_name" "Armada Proton 11.0"
                "from_oslist" "windows"
                "to_oslist" "linux"
            }
        }
    }''',
}


def archive(files=FILES, executable=True, extra=()):
    output = BytesIO()
    with tarfile.open(fileobj=output, mode="w:gz") as tar:
        for name, data in files.items():
            item = tarfile.TarInfo("armada-proton/" + name)
            item.size = len(data)
            item.mode = 0o6755 if name in ("proton", "copy") and executable else 0o644
            tar.addfile(item, BytesIO(data))
        for name, kind, link in extra:
            item = tarfile.TarInfo(name)
            item.type, item.linkname = kind, link
            tar.addfile(item)
    return output.getvalue()


class InstallTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.steam = Path(temp.name)
        self.tools = self.steam / "compatibilitytools.d"
        self.tools.mkdir()
        self.target = self.tools / "armada-proton"
        self.redirect = None
        self.release(archive())

    def release(self, package, checksum=None):
        if checksum is None:
            checksum = sha256(package).hexdigest().encode() + b"  armada-proton.tar.gz\n"
        self.responses = {URL: package, URL + ".sha256": checksum}
        self.assets = [
            dict(name=url.rsplit("/", 1)[1], browser_download_url=url,
                 size=len(data), digest="sha256:" + sha256(data).hexdigest())
            for url, data in self.responses.items()
        ]

    def invoke(self, success=False, on_download=None):
        self.responses[LATEST] = json.dumps(dict(tag_name="v11.0", assets=self.assets)).encode()

        def respond(connection, request, **options):
            url = request.full_url
            if url == URL and on_download:
                on_download()
            headers = Message()
            if url == URL and self.redirect:
                headers["Location"] = self.redirect
                response = addinfourl(BytesIO(), headers, url, 302)
            else:
                response = addinfourl(BytesIO(self.responses[url]), headers, url, 200)
            response.msg = "Fixture"
            return response

        stdout, stderr = StringIO(), StringIO()
        with TemporaryDirectory(dir=self.tools) as staging, \
                patch("urllib.request.AbstractHTTPHandler.do_open", side_effect=respond), \
                redirect_stdout(stdout), redirect_stderr(stderr):
            status = install.main([str(self.steam), staging])
        self.assertEqual(status, 0 if success else 1, stderr.getvalue())
        self.assertEqual(len(stderr.getvalue().splitlines()), 0 if success else 1)
        return stdout.getvalue().splitlines()

    def rejected(self):
        phases = self.invoke()
        self.assertFalse(os.path.lexists(self.target))
        self.assertNotIn("publish", phases)
        return phases

    def test_installs_with_stable_steam_id_and_internal_symlinks(self):
        self.release(archive(extra=[
            ("armada-proton/run", tarfile.SYMTYPE, "bin/launcher"),
            ("armada-proton/bin/launcher", tarfile.SYMTYPE, "../proton"),
        ]))
        phases = self.invoke(success=True)
        self.assertEqual(phases, ["download 0", "download 100", "verify", "extract", "publish"])
        self.assertTrue(os.access(self.target / "proton", os.X_OK))
        self.assertEqual((self.target / "proton").stat().st_mode & 0o7777, 0o755)
        self.assertEqual((self.target / "bin/launcher").readlink(), Path("../proton"))
        self.assertEqual((self.target / "run").read_bytes(), FILES["proton"])
        tool = (self.target / "compatibilitytool.vdf").read_text()
        self.assertIn('"armada-proton"', tool)
        self.assertNotIn('"armada-proton-11.0"', tool)
        self.assertIn('"display_name" "Armada Proton 11.0"', tool)
        self.assertEqual(list(self.tools.iterdir()), [self.target])

    def test_checksum_required_even_without_github_digests(self):
        package = archive()
        for checksum in (b"0" * 64 + b"  armada-proton.tar.gz\n",
                         sha256(package).hexdigest().encode() + b"  other.tar.gz\n"):
            with self.subTest(checksum=checksum):
                self.release(package, checksum)
                for asset in self.assets:
                    del asset["digest"]
                self.assertNotIn("extract", self.rejected())
        self.release(package)
        for asset in self.assets:
            del asset["digest"]
        self.invoke(success=True)

    def test_rejects_corrupt_incomplete_or_oversized_downloads(self):
        for url in (URL, URL + ".sha256"):
            original = self.responses[url]
            for invalid in (original[:-1], original + b"x", b"x" * len(original)):
                with self.subTest(url=url, length=len(invalid)):
                    self.responses[url] = invalid
                    self.assertNotIn("extract", self.rejected())
            self.responses[url] = original
        for asset in self.assets:
            with self.subTest(name=asset["name"]):
                digest = asset["digest"]
                asset["digest"] = "sha256:" + "0" * 64
                self.assertNotIn("extract", self.rejected())
                asset["digest"] = digest

    def test_requires_matching_release_paths_and_sizes(self):
        for url in (URL.replace("https:", "http:"), URL.replace("v11.0", "other"),
                    URL.replace("github.com", "github.com.example")):
            with self.subTest(url=url):
                self.assets[0]["browser_download_url"] = url
                self.responses[url] = self.responses[URL]
                self.rejected()
        self.assets[0]["browser_download_url"] = URL
        for size in (0, True, -1, 1 << 31):
            with self.subTest(size=size):
                self.assets[0]["size"] = size
                self.rejected()
        self.assets[0]["size"] = len(self.responses[URL])
        self.assets.append(self.assets[0])
        self.rejected()
        self.assets = self.assets[:1]
        self.rejected()

    def test_only_follows_https_redirects_to_github_assets(self):
        for url in ("http://release-assets.githubusercontent.com/asset", "https://example.org/asset"):
            with self.subTest(url=url):
                self.redirect = url
                self.responses[url] = self.responses[URL]
                self.rejected()
        self.redirect = "https://release-assets.githubusercontent.com/asset"
        self.responses[self.redirect] = self.responses[URL]
        self.invoke(success=True)

    def test_invalid_proton_payloads(self):
        for name, bad_data in (
            ("proton", b""),
            ("version", b"123 experimental-11.0-armada-10.0\n"),
            ("toolmanifest.vdf", FILES["toolmanifest.vdf"].replace(b"/proton", b"/other")),
            ("toolmanifest.vdf", FILES["toolmanifest.vdf"].replace(b"4185400", b"0")),
            ("compatibilitytool.vdf", FILES["compatibilitytool.vdf"].replace(b"windows", b"macos")),
            ("compatibilitytool.vdf", FILES["compatibilitytool.vdf"].replace(b"linux", b"windows")),
        ):
            with self.subTest(name=name, data=bad_data):
                self.release(archive(FILES | {name: bad_data}))
                self.assertIn("extract", self.rejected())
        self.release(archive(executable=False))
        self.rejected()
        for name in FILES:
            with self.subTest(symlink=name):
                files = FILES.copy()
                files["copy"] = files.pop(name)
                self.release(archive(files, extra=[("armada-proton/" + name, tarfile.SYMTYPE, "copy")]))
                self.rejected()

    def test_refuses_escape_paths_links_and_special_files(self):
        outside = self.tools / "untouched"
        outside.write_bytes(b"original")
        for entry in (
            ("armada-proton/../../untouched", tarfile.REGTYPE, ""),
            (str(outside), tarfile.REGTYPE, ""),
            ("other/proton", tarfile.REGTYPE, ""),
            ("armada-proton/link", tarfile.SYMTYPE, "../untouched"),
            ("armada-proton/link", tarfile.SYMTYPE, str(outside)),
            ("armada-proton/link", tarfile.LNKTYPE, "armada-proton/proton"),
            ("armada-proton/pipe", tarfile.FIFOTYPE, ""),
        ):
            with self.subTest(entry=entry):
                self.release(archive(extra=[entry]))
                self.assertIn("extract", self.rejected())
                self.assertEqual(outside.read_bytes(), b"original")

    def test_limits_unpacked_size_and_member_count(self):
        with patch.object(install, "MAX_UNPACKED", sum(map(len, FILES.values())) - 1):
            self.rejected()
        with patch.object(install, "MAX_MEMBERS", len(FILES) - 1):
            self.rejected()

    def test_refuses_link_ancestors_cycles_and_chains_that_escape(self):
        for entries in (
            [("alias", tarfile.SYMTYPE, "."), ("alias/file", tarfile.REGTYPE, "")],
            [("a", tarfile.SYMTYPE, "b"), ("b", tarfile.SYMTYPE, "a")],
            [("file", tarfile.SYMTYPE, "sub/up/../../outside"), ("sub/up", tarfile.SYMTYPE, "..")],
            [("bin/link", tarfile.SYMTYPE, "../forward"), ("forward", tarfile.SYMTYPE, "../outside")],
            [("proton", tarfile.REGTYPE, "")],
        ):
            with self.subTest(entries=entries):
                self.release(archive(extra=[("armada-proton/" + n, k, link) for n, k, link in entries]))
                self.assertIn("extract", self.rejected())

    def test_leaves_existing_installation_and_dangling_symlink_alone(self):
        self.target.mkdir()
        existing = self.target / "proton"
        existing.write_text("existing")
        self.invoke()
        self.assertEqual(existing.read_text(), "existing")
        self.target.rename(self.tools / "other")
        self.target.symlink_to("missing")
        self.invoke()
        self.assertEqual(self.target.readlink(), Path("missing"))

    def test_atomic_publish_cannot_replace_a_concurrent_empty_directory(self):
        phases = self.invoke(on_download=self.target.mkdir)
        self.assertIn("publish", phases)
        self.assertEqual(list(self.target.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
