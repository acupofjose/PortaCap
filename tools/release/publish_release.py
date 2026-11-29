#!/usr/bin/env python3
"""Checks a release tag and publishes a tagged build as a GitHub release (D-022).

The Gitea workflow runs this for every `v*` tag:

    python3 tools/release/publish_release.py check v1.2.0
    python3 tools/release/publish_release.py publish v1.2.0 dist

`check` runs before the builds: the tag must name the version in Cargo.toml and sit on main,
its release notes (docs/releases/v1.2.0.md) must be filled in and rewritten in the tagged
commit, and the token must be allowed to push to GitHub. It writes nothing. `publish` runs
after both apps are built: it pushes the tag (and main, if that only moves it forward) to
GitHub, fills a draft release with the notes and downloads and then publishes it, so nobody
sees half a release.

Before tagging, `python3 tools/release/publish_release.py notes v1.2.0` tests the version and
notes alone; it needs no token.

The GitHub token is read from the RELEASE_GITHUB_TOKEN environment variable and is never put
on a command line or printed. Only the Python standard library is used.
"""

import argparse
import base64
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request

REPOSITORY = "acupofjose/PortaCap"
API_URL = "https://api.github.com"
UPLOAD_URL = "https://uploads.github.com"
GIT_URL = "https://github.com/" + REPOSITORY + ".git"
TOKEN_VARIABLE = "RELEASE_GITHUB_TOKEN"
# The downloads every release must have; `{version}` is the version in Cargo.toml.
ASSET_NAMES = (
    "PortaCap-{version}-macos-arm64.dmg",
    "PortaCap-{version}-windows-x64.zip",
)
# Where the notes of each release are kept, as `<tag>.md`, and the headings they must fill.
NOTES_DIRECTORY = "docs/releases"
NOTES_SECTIONS = ("Summary", "Bug fixes", "Platform changes")
# The branch releases are cut from, here and on GitHub.
MAIN_BRANCH = "main"
RELEASES_PER_PAGE = 100


class ReleaseError(Exception):
    """Why the release cannot go on, worded for the build log."""


def read_workspace_version(cargo_toml_text):
    """The first `version = "..."` line of the root Cargo.toml, as the bundle scripts read it."""
    match = re.search(r'^version = "([^"]+)"', cargo_toml_text, re.MULTILINE)
    if not match:
        raise ReleaseError("Cargo.toml has no version line")
    return match.group(1)


def check_tag_names_version(tag, version):
    """Fails unless the tag is "v" followed by the version, which names the downloads."""
    if tag != "v" + version:
        raise ReleaseError(
            f"tag {tag} does not match version {version} in Cargo.toml; "
            f"set the version first, or tag v{version}"
        )


def find_assets(directory, version):
    """Paths of every download the release needs; fails if one is missing or empty."""
    paths = [os.path.join(directory, name.format(version=version)) for name in ASSET_NAMES]
    missing = [path for path in paths if not os.path.isfile(path) or os.path.getsize(path) == 0]
    if missing:
        raise ReleaseError("missing or empty downloads: " + ", ".join(missing))
    return paths


def read_release_notes(repository_directory, tag):
    """The tag's notes without comments; fails unless every section is filled in."""
    name = f"{NOTES_DIRECTORY}/{tag}.md"
    try:
        with open(os.path.join(repository_directory, name), encoding="utf-8") as file:
            text = file.read()
    except FileNotFoundError:
        raise ReleaseError(
            f"{name} is missing; write the release notes from {NOTES_DIRECTORY}/TEMPLATE.md "
            "and commit them before tagging"
        )
    notes = re.sub(r"<!--.*?-->", "", text, flags=re.DOTALL).strip()
    empty = [title for title in NOTES_SECTIONS if not section_has_text(notes, title)]
    if empty:
        raise ReleaseError(
            f"{name} needs text under: " + ", ".join(empty) + ' (write "None." if nothing)'
        )
    return notes


def section_has_text(notes, title):
    """Whether the "## title" section has any line that is not blank or a heading."""
    is_inside = False
    for line in notes.splitlines():
        if line.startswith("## "):
            is_inside = line[3:].strip() == title
        elif is_inside and line.strip() and not line.startswith("#"):
            return True
    return False


class Git:
    """Runs git in one checkout, signing in to one remote address with the token."""

    def __init__(self, directory, remote_url, token):
        self.directory = directory
        self.remote_url = remote_url
        self.environment = dict(os.environ, GIT_TERMINAL_PROMPT="0")
        if token:
            self.environment.update(sign_in_settings(remote_url, token))

    def run(self, *arguments):
        """Git's output, without the final newline; fails with git's own message."""
        result = self.attempt(*arguments)
        if result.returncode != 0:
            raise ReleaseError(f"git {arguments[0]} failed: {result.stderr.strip()}")
        return result.stdout.strip()

    def attempt(self, *arguments):
        """The finished git process, whether or not it succeeded."""
        return subprocess.run(
            ["git", *arguments],
            cwd=self.directory,
            env=self.environment,
            capture_output=True,
            text=True,
            check=False,
        )

    def is_ancestor(self, older, newer):
        """Whether `older` is in the history of `newer`; unknown commits answer no."""
        return self.attempt("merge-base", "--is-ancestor", older, newer).returncode == 0

    def remote_object(self, reference):
        """The object a reference names on the remote, or None if it has no such reference."""
        listing = self.run("ls-remote", self.remote_url, reference)
        for line in listing.splitlines():
            object_name, name = line.split("\t", 1)
            if name == reference:
                return object_name
        return None


def sign_in_settings(remote_url, token):
    """Environment settings that make git send the token to `remote_url` and nowhere else.

    Settings passed this way stay out of the process list and the checkout's config file. The
    empty credential helper stops git falling back to a login stored on the runner.
    <https://git-scm.com/docs/git-config#Documentation/git-config.txt-GITCONFIGCOUNT>
    """
    credentials = base64.b64encode(f"x-access-token:{token}".encode()).decode()
    return {
        "GIT_CONFIG_COUNT": "2",
        "GIT_CONFIG_KEY_0": f"http.{remote_url}.extraheader",
        "GIT_CONFIG_VALUE_0": f"AUTHORIZATION: basic {credentials}",
        "GIT_CONFIG_KEY_1": "credential.helper",
        "GIT_CONFIG_VALUE_1": "",
    }


def tagged_commit(git, tag):
    """The commit the tag points at; fails unless it is on main."""
    commit = git.run("rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}")
    if not git.is_ancestor(commit, f"refs/remotes/origin/{MAIN_BRANCH}"):
        raise ReleaseError(f"tag {tag} is not on {MAIN_BRANCH}; releases are made from it")
    return commit


def check_notes_are_fresh(git, tag):
    """Fails unless the tagged commit changes the tag's notes, which are rewritten for every
    tag so that nothing committed after a draft is left out."""
    commit = tagged_commit(git, tag)
    name = f"{NOTES_DIRECTORY}/{tag}.md"
    # Exit code 1 means the file differs from the commit's first parent, 0 that it does not.
    result = git.attempt("diff", "--quiet", f"{commit}^1", commit, "--", name)
    if result.returncode == 0:
        raise ReleaseError(
            f"the commit tagged {tag} does not change {name}; write the notes again, "
            "commit them and tag that commit"
        )
    if result.returncode != 1:
        raise ReleaseError(f"git diff failed: {result.stderr.strip()}")


def check_remote_tag(git, tag):
    """Fails if GitHub already has this tag naming something else. A tag is never moved."""
    there = git.remote_object(f"refs/tags/{tag}")
    here = git.run("rev-parse", "--verify", f"refs/tags/{tag}")
    if there is not None and there != here:
        raise ReleaseError(f"GitHub already has a different tag {tag}; it was left as it is")


def push_source(git, tag, dry_run=False):
    """Pushes the tag to GitHub, and main when that only moves GitHub's main forward."""
    commit = tagged_commit(git, tag)
    check_remote_tag(git, tag)
    flags = ["--dry-run"] if dry_run else []
    git.run("push", *flags, git.remote_url, f"refs/tags/{tag}:refs/tags/{tag}")
    main_reference = f"refs/heads/{MAIN_BRANCH}"
    remote_main = git.remote_object(main_reference)
    if remote_main is None or git.is_ancestor(remote_main, commit):
        git.run("push", *flags, git.remote_url, f"{commit}:{main_reference}")
    elif not git.is_ancestor(commit, remote_main):
        print(f"::warning::GitHub's {MAIN_BRANCH} has other commits; it was not changed.")


class GitHub:
    """The few GitHub release calls this script needs."""

    def __init__(self, token, api_url=API_URL, upload_url=UPLOAD_URL):
        self.token = token
        self.releases_url = f"{api_url}/repos/{REPOSITORY}/releases"
        self.assets_url = f"{upload_url}/repos/{REPOSITORY}/releases"

    def request(self, method, url, body=None, content_type="application/json"):
        """The parsed JSON answer (None for an empty one); fails with GitHub's message."""
        request = urllib.request.Request(url, data=body, method=method)
        request.add_header("Accept", "application/vnd.github+json")
        request.add_header("Authorization", f"Bearer {self.token}")
        request.add_header("User-Agent", "release-script")
        if body is not None:
            request.add_header("Content-Type", content_type)
        try:
            with urllib.request.urlopen(request, timeout=300) as answer:
                text = answer.read()
        except urllib.error.HTTPError as error:
            with error:
                detail = error.read().decode(errors="replace")[:500]
            raise ReleaseError(f"GitHub answered {error.code} to {method} {url}: {detail}")
        except urllib.error.URLError as error:
            raise ReleaseError(f"could not reach GitHub for {method} {url}: {error.reason}")
        return json.loads(text) if text else None

    def find_release(self, tag):
        """The release for a tag, drafts included, or None."""
        page = 1
        while True:
            query = f"?per_page={RELEASES_PER_PAGE}&page={page}"
            releases = self.request("GET", self.releases_url + query)
            for release in releases:
                if release["tag_name"] == tag:
                    return release
            if len(releases) < RELEASES_PER_PAGE:
                return None
            page += 1

    def create_draft(self, tag, notes):
        """A new, unpublished release for the tag."""
        settings = {
            "tag_name": tag,
            "name": "PortaCap " + tag[1:],
            "draft": True,
            "prerelease": is_prerelease(tag),
            "body": notes,
        }
        return self.request("POST", self.releases_url, json.dumps(settings).encode())

    def upload(self, release, path):
        """Adds one file to a release, replacing a file of that name left by an earlier try."""
        name = os.path.basename(path)
        for asset in release.get("assets", []):
            if asset["name"] == name:
                self.request("DELETE", f"{self.releases_url}/assets/{asset['id']}")
        with open(path, "rb") as file:
            content = file.read()
        url = f"{self.assets_url}/{release['id']}/assets?name={urllib.parse.quote(name)}"
        uploaded = self.request("POST", url, content, "application/octet-stream")
        if uploaded["size"] != len(content):
            raise ReleaseError(f"{name} arrived with the wrong size; run the job again")

    def publish(self, release, tag, notes):
        """Makes a draft visible. "legacy" keeps an older version from becoming "latest"."""
        settings = {
            "body": notes,
            "draft": False,
            "prerelease": is_prerelease(tag),
            "make_latest": "false" if is_prerelease(tag) else "legacy",
        }
        url = f"{self.releases_url}/{release['id']}"
        return self.request("PATCH", url, json.dumps(settings).encode())


def is_prerelease(tag):
    """Whether the tag names a test version such as v1.2.0-rc1."""
    return "-" in tag


def publish_release(github, tag, notes, asset_paths):
    """Publishes the tag's release. A release that is already published is not changed."""
    release = github.find_release(tag)
    if release and not release["draft"]:
        present = {asset["name"] for asset in release.get("assets", [])}
        wanted = {os.path.basename(path) for path in asset_paths}
        if wanted <= present:
            print(f"Release {tag} is already published with every download; nothing to do.")
            return
        raise ReleaseError(
            f"release {tag} is already published but lacks downloads; "
            "delete it on GitHub and run this job again"
        )
    release = release or github.create_draft(tag, notes)
    for path in asset_paths:
        print(f"Uploading {os.path.basename(path)}")
        github.upload(release, path)
    published = github.publish(release, tag, notes)
    print(f"Published {published['html_url']}")


def read_token(environment):
    """The GitHub token from the environment."""
    token = environment.get(TOKEN_VARIABLE, "").strip()
    if not token:
        raise ReleaseError(
            f"{TOKEN_VARIABLE} is empty; add it as a secret of the Gitea repository "
            "(docs/DEVELOPMENT.md, \"Releasing\")"
        )
    return token


def parse_arguments(arguments):
    """The command line: `notes <tag>`, `check <tag>` or `publish <tag> <directory>`."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("notes", help="test the version and release notes").add_argument("tag")
    commands.add_parser("check", help="test the tag, notes and token").add_argument("tag")
    publish = commands.add_parser("publish", help="push to GitHub and publish the release")
    publish.add_argument("tag")
    publish.add_argument("directory", help="folder holding the downloads")
    return parser.parse_args(arguments)


def run(arguments, repository_directory):
    """Carries out one command."""
    options = parse_arguments(arguments)
    with open(os.path.join(repository_directory, "Cargo.toml"), encoding="utf-8") as file:
        version = read_workspace_version(file.read())
    check_tag_names_version(options.tag, version)
    notes = read_release_notes(repository_directory, options.tag)
    if options.command == "notes":
        print(f"The notes for {options.tag} are ready.")
        return
    token = read_token(os.environ)
    git = Git(repository_directory, GIT_URL, token)
    github = GitHub(token)
    check_notes_are_fresh(git, options.tag)
    if options.command == "check":
        github.find_release(options.tag)
        push_source(git, options.tag, dry_run=True)
        print(f"{options.tag} can be released.")
        return
    asset_paths = find_assets(options.directory, version)
    push_source(git, options.tag)
    publish_release(github, options.tag, notes, asset_paths)


def main():
    """Entry point: prints the reason and exits with 1 when the release cannot go on."""
    script_directory = os.path.dirname(os.path.abspath(__file__))
    repository_directory = os.path.dirname(os.path.dirname(script_directory))
    try:
        run(sys.argv[1:], repository_directory)
    except ReleaseError as error:
        print(f"::error::{error}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
