# Releases and updates

## Making a release

1. Set `version` in `Cargo.toml` (three numbers) and build once for `Cargo.lock`.
2. Write `docs/releases/VERSION.md`, for players. A part under the title
   `# Русский` and one under `# English`; the launcher shows the one in the
   player's language. Headings, lists and paragraphs are understood.
3. When the build of that commit has passed, tag it: `git tag vVERSION`, and push
   the tag. `release.yml` builds and tests the packages and makes a draft.
4. Look at the draft and publish it. Only then do launchers see it.

Never change the files of a published release; make a new one. A release that is
marked as a pre-release is offered to nobody.

## How the launcher updates

- It reads the last ten releases from GitHub, over HTTPS only, and keeps them for
  days without a network (`releases.json` in the user's data folder).
- The newest with a package for this system, `parkan-SYSTEM-MACHINE.zip`, is
  downloaded and compared with its size and `SHA256SUMS.txt`.
- It is unpacked to `versions/new`, has to answer to `--version`, and only then
  gets its name, `versions/1.2.3`. Whatever happens before that changes nothing.
- The launcher starts it and closes. From then on, the program the player
  unpacked starts the newest version; if that ends at once with an error, it
  goes on itself. The last two versions are kept.

The checksum finds damage, not a thief: whoever can publish releases of the
project can give everybody a program. Protect that account.

Old launchers have to understand new releases, so the names of the packages, the
place of the program inside (`install.rs`, `tools/package.py`), `--version` and
`--stay` must stay as they are.
