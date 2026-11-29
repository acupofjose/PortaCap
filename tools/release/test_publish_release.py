"""Tests for publish_release.py, using temporary git repositories and a stand-in for GitHub on
this computer. Run: python3 -m unittest discover tools/release"""

import contextlib
import io
import json
import os
import subprocess
import tempfile
import threading
import unittest
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import publish_release as release_script

TAG = "v1.2.0"
NOTES = (
    "## Summary\n\n- New.\n\n"
    "## Bug fixes\n\nNone.\n\n"
    "## Platform changes\n\n### macOS\n\n- Fix."
)


class FakeGitHub(ThreadingHTTPServer):
    """Keeps releases in memory and answers the release calls the script makes."""

    def __init__(self):
        super().__init__(("127.0.0.1", 0), FakeGitHubHandler)
        self.releases = []
        self.calls = []
        self.upload_status = 201

    @property
    def address(self):
        return f"http://127.0.0.1:{self.server_address[1]}"


class FakeGitHubHandler(BaseHTTPRequestHandler):
    def log_message(self, *arguments):
        """Keeps the test output quiet."""

    def answer(self, status, body=None):
        content = b"" if body is None else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)

    def body(self):
        return self.rfile.read(int(self.headers.get("Content-Length", 0)))

    def record(self):
        self.server.calls.append((self.command, self.path, self.headers.get("Authorization")))

    def do_GET(self):
        self.record()
        self.answer(200, self.server.releases)

    def do_POST(self):
        self.record()
        url = urllib.parse.urlparse(self.path)
        content = self.body()
        if not url.path.endswith("/assets"):
            release = dict(json.loads(content), id=len(self.server.releases) + 1, assets=[])
            self.server.releases.append(release)
            self.answer(201, release)
            return
        if self.server.upload_status != 201:
            self.answer(self.server.upload_status, {"message": "upload refused"})
            return
        release = self.server.releases[int(url.path.split("/")[-2]) - 1]
        name = urllib.parse.parse_qs(url.query)["name"][0]
        asset = {"id": len(release["assets"]) + 10, "name": name, "size": len(content)}
        release["assets"].append(asset)
        self.answer(201, asset)

    def do_PATCH(self):
        self.record()
        release = self.server.releases[int(self.path.split("/")[-1]) - 1]
        release.update(json.loads(self.body()), html_url="https://example.invalid/release")
        self.answer(200, release)

    def do_DELETE(self):
        self.record()
        asset_id = int(self.path.split("/")[-1])
        for release in self.server.releases:
            release["assets"] = [a for a in release["assets"] if a["id"] != asset_id]
        self.answer(204)


class VersionAndAssetTests(unittest.TestCase):
    def test_reads_the_workspace_version(self):
        text = '[workspace.package]\nversion = "1.2.0"\n\n[dependencies]\nversion = "9"\n'
        self.assertEqual(release_script.read_workspace_version(text), "1.2.0")

    def test_reads_the_version_of_this_repository(self):
        root = os.path.join(os.path.dirname(__file__), "..", "..", "Cargo.toml")
        with open(root, encoding="utf-8") as file:
            version = release_script.read_workspace_version(file.read())
        self.assertRegex(version, r"^\d+\.\d+\.\d+")

    def test_a_tag_must_name_the_version(self):
        release_script.check_tag_names_version("v1.2.0", "1.2.0")
        for tag in ("v1.1.0", "1.2.0", "v1.2.0-rc1"):
            with self.subTest(tag=tag), self.assertRaises(release_script.ReleaseError):
                release_script.check_tag_names_version(tag, "1.2.0")

    def test_every_download_must_be_there_and_not_empty(self):
        with tempfile.TemporaryDirectory() as folder:
            mac = os.path.join(folder, "PortaCap-1.2.0-macos-arm64.dmg")
            windows = os.path.join(folder, "PortaCap-1.2.0-windows-x64.zip")
            write(mac, b"image")
            write(windows, b"")
            with self.assertRaisesRegex(release_script.ReleaseError, "windows-x64"):
                release_script.find_assets(folder, "1.2.0")
            write(windows, b"zip")
            self.assertEqual(release_script.find_assets(folder, "1.2.0"), [mac, windows])

    def test_a_missing_token_is_explained(self):
        with self.assertRaisesRegex(release_script.ReleaseError, "RELEASE_GITHUB_TOKEN"):
            release_script.read_token({"RELEASE_GITHUB_TOKEN": "  "})


class ReleaseNotesTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.repository = folder.name
        os.makedirs(os.path.join(self.repository, "docs", "releases"))

    def read(self, text):
        path = os.path.join(self.repository, "docs", "releases", TAG + ".md")
        write(path, text.encode())
        return release_script.read_release_notes(self.repository, TAG)

    def test_reads_filled_notes_without_comments(self):
        self.assertEqual(self.read("<!-- how to\nwrite -->\n" + NOTES + "\n"), NOTES)

    def test_missing_notes_are_explained(self):
        with self.assertRaisesRegex(release_script.ReleaseError, "v1.2.0.md is missing"):
            release_script.read_release_notes(self.repository, TAG)

    def test_every_section_needs_text(self):
        for left_out, text in (
            ("Bug fixes", NOTES.replace("None.", "<!-- later -->")),
            ("Platform changes", NOTES.replace("- Fix.", "")),
            ("Summary", NOTES.replace("## Summary", "## Overview")),
        ):
            with self.subTest(left_out), self.assertRaisesRegex(
                release_script.ReleaseError, "under: " + left_out
            ):
                self.read(text)

    def test_the_unfilled_template_is_refused(self):
        template = os.path.join(
            os.path.dirname(__file__), "..", "..", "docs", "releases", "TEMPLATE.md"
        )
        with open(template, encoding="utf-8") as file:
            text = file.read()
        with self.assertRaisesRegex(
            release_script.ReleaseError, "under: Summary, Bug fixes, Platform changes"
        ):
            self.read(text)


class PublishTests(unittest.TestCase):
    def setUp(self):
        self.server = FakeGitHub()
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.paths = [os.path.join(folder.name, name) for name in ("app.dmg", "app.zip")]
        for path in self.paths:
            write(path, b"content of " + os.path.basename(path).encode())
        self.github = release_script.GitHub("secret", self.server.address, self.server.address)

    def publish(self, tag=TAG, notes=NOTES):
        with contextlib.redirect_stdout(io.StringIO()):
            release_script.publish_release(self.github, tag, notes, self.paths)

    def methods(self):
        return [method for method, _, _ in self.server.calls]

    def test_fills_a_draft_and_publishes_it_last(self):
        self.publish()
        release = self.server.releases[0]
        self.assertFalse(release["draft"])
        self.assertFalse(release["prerelease"])
        self.assertEqual(release["make_latest"], "legacy")
        self.assertEqual(release["body"], NOTES)
        self.assertEqual([a["name"] for a in release["assets"]], ["app.dmg", "app.zip"])
        self.assertEqual(self.methods(), ["GET", "POST", "POST", "POST", "PATCH"])
        self.assertEqual({token for _, _, token in self.server.calls}, {"Bearer secret"})

    def test_a_test_version_is_not_offered_as_the_latest(self):
        self.publish("v1.2.0-rc1")
        self.assertTrue(self.server.releases[0]["prerelease"])
        self.assertEqual(self.server.releases[0]["make_latest"], "false")

    def test_a_failed_upload_leaves_the_release_unpublished_and_can_be_retried(self):
        self.server.upload_status = 500
        with self.assertRaisesRegex(release_script.ReleaseError, "500"):
            self.publish()
        self.assertTrue(self.server.releases[0]["draft"])
        self.server.upload_status = 201
        self.server.releases[0]["assets"] = [{"id": 5, "name": "app.dmg", "size": 1}]
        self.publish(notes="corrected notes")
        self.assertEqual(self.server.releases[0]["body"], "corrected notes")
        self.assertEqual(len(self.server.releases), 1)
        self.assertIn("DELETE", self.methods())
        self.assertEqual(len(self.server.releases[0]["assets"]), 2)

    def test_a_published_release_is_left_alone(self):
        self.publish()
        self.server.calls.clear()
        self.publish()
        self.assertEqual(self.methods(), ["GET"])

    def test_a_published_release_without_its_downloads_is_an_error(self):
        self.server.releases.append({"id": 1, "tag_name": TAG, "draft": False, "assets": []})
        with self.assertRaisesRegex(release_script.ReleaseError, "lacks downloads"):
            self.publish()
        self.assertEqual(self.methods(), ["GET"])


class PushTests(unittest.TestCase):
    """A bare repository stands in for GitHub; `origin/main` is set as a checkout has it."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.checkout = os.path.join(folder.name, "checkout")
        self.github = os.path.join(folder.name, "github.git")
        run_git(folder.name, "init", "--quiet", "--bare", "--initial-branch=main", self.github)
        run_git(folder.name, "init", "--quiet", "--initial-branch=main", self.checkout)
        self.first = self.commit("first")
        run_git(self.checkout, "push", "--quiet", self.github, "main")
        self.second = self.commit("second")
        self.tag(TAG)
        self.git = release_script.Git(self.checkout, self.github, token="")

    def commit(self, message):
        identity = ("-c", "user.name=Test", "-c", "user.email=test@example.invalid")
        run_git(self.checkout, *identity, "commit", "--quiet", "--allow-empty", "-m", message)
        commit = run_git(self.checkout, "rev-parse", "HEAD")
        run_git(self.checkout, "update-ref", "refs/remotes/origin/main", commit)
        return commit

    def tag(self, name):
        identity = ("-c", "user.name=Test", "-c", "user.email=test@example.invalid")
        run_git(self.checkout, *identity, "tag", "-a", name, "-m", name)

    def on_github(self, reference):
        return self.git.remote_object(reference)

    def commit_notes(self, tag, text):
        folder = os.path.join(self.checkout, "docs", "releases")
        os.makedirs(folder, exist_ok=True)
        write(os.path.join(folder, tag + ".md"), text.encode())
        run_git(self.checkout, "add", "docs")
        self.commit("notes")

    def test_notes_must_be_rewritten_in_the_tagged_commit(self):
        self.commit_notes("v1.3.0", "first draft")
        self.tag("v1.3.0")
        release_script.check_notes_are_fresh(self.git, "v1.3.0")
        self.commit_notes("v1.4.0", "draft")
        self.commit("a fix made after the draft")
        self.tag("v1.4.0")
        with self.assertRaisesRegex(release_script.ReleaseError, "write the notes again"):
            release_script.check_notes_are_fresh(self.git, "v1.4.0")

    def test_pushes_the_tag_and_moves_main_forward(self):
        release_script.push_source(self.git, TAG)
        self.assertEqual(self.on_github("refs/heads/main"), self.second)
        self.assertEqual(
            self.on_github(f"refs/tags/{TAG}"), run_git(self.checkout, "rev-parse", TAG)
        )

    def test_a_dry_run_changes_nothing(self):
        release_script.push_source(self.git, TAG, dry_run=True)
        self.assertEqual(self.on_github("refs/heads/main"), self.first)
        self.assertIsNone(self.on_github(f"refs/tags/{TAG}"))

    def test_running_again_is_harmless(self):
        release_script.push_source(self.git, TAG)
        release_script.push_source(self.git, TAG)
        self.assertEqual(self.on_github("refs/heads/main"), self.second)

    def test_a_newer_main_on_github_is_not_moved_back(self):
        third = self.commit("third")
        run_git(self.checkout, "push", "--quiet", self.github, "main")
        release_script.push_source(self.git, TAG)
        self.assertEqual(self.on_github("refs/heads/main"), third)

    def test_a_main_with_other_commits_is_left_alone_with_a_warning(self):
        other = self.commit("only on GitHub")
        run_git(self.checkout, "push", "--quiet", self.github, "main")
        run_git(self.checkout, "reset", "--quiet", "--hard", self.second)
        run_git(self.checkout, "update-ref", "refs/remotes/origin/main", self.second)
        self.commit("only here")
        self.tag("v1.3.0")
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            release_script.push_source(self.git, "v1.3.0")
        self.assertIn("::warning::", output.getvalue())
        self.assertEqual(self.on_github("refs/heads/main"), other)
        self.assertIsNotNone(self.on_github("refs/tags/v1.3.0"))

    def test_a_tag_off_main_is_refused(self):
        run_git(self.checkout, "update-ref", "refs/remotes/origin/main", self.first)
        with self.assertRaisesRegex(release_script.ReleaseError, "not on main"):
            release_script.push_source(self.git, TAG)
        self.assertIsNone(self.on_github(f"refs/tags/{TAG}"))

    def test_an_existing_different_tag_is_never_moved(self):
        run_git(self.checkout, "push", "--quiet", self.github, f"{self.first}:refs/tags/{TAG}")
        with self.assertRaisesRegex(release_script.ReleaseError, "different tag"):
            release_script.push_source(self.git, TAG)
        self.assertEqual(self.on_github(f"refs/tags/{TAG}"), self.first)

    def test_git_signs_in_to_the_release_address_and_nowhere_else(self):
        server = FakeGitHub()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        signed_in = f"{server.address}/signed-in.git"
        git = release_script.Git(self.checkout, signed_in, token="secret")
        git.attempt("ls-remote", signed_in)
        git.attempt("ls-remote", f"{server.address}/other.git")
        headers = {path.split("/")[1]: token for _, path, token in server.calls}
        self.assertEqual(headers["signed-in.git"], "basic eC1hY2Nlc3MtdG9rZW46c2VjcmV0")
        self.assertIsNone(headers["other.git"])
        self.assertEqual(git.run("config", "credential.helper"), "")


def write(path, content):
    with open(path, "wb") as file:
        file.write(content)


def run_git(directory, *arguments):
    result = subprocess.run(
        ["git", *arguments], cwd=directory, capture_output=True, text=True, check=True
    )
    return result.stdout.strip()


if __name__ == "__main__":
    unittest.main()
