# Releasing Patina Player

GitHub Actions builds x86_64 and aarch64 packages on native runners using the Ubuntu 24.04 release container (glibc 2.39, PipeWire 1.0). Supported systems are Ubuntu 24.04+, Debian 13+, Fedora and Arch. The workflow installs the packages and launches the player on Ubuntu 24.04, Debian trixie and Fedora latest on both architectures. On x86_64 it also builds the binary AUR recipe with an unprivileged Arch Linux user, then installs and launches the resulting package.

The same workflow calls `desktop-packages.yml`, which builds a Windows x86_64 installer and a universal macOS disk image. It installs each one on a clean runner, starts the app, waits for its first frame, takes a screenshot and removes it again. The Mac app is started on both Apple silicon and Intel. A failure on any system stops the draft.

## Configure repository secrets once

From an authenticated GitHub CLI session with admin access to the repository, run the following commands. The first reads the complete existing minisign key file. Its public half must match `packaging/minisign.pub`. The other commands prompt for each value without putting it in shell history.

```sh
repo=trevor-orbit-sling/patina-player
gh secret set MINISIGN_SECRET_KEY --repo "$repo" < "${XDG_CONFIG_HOME:-$HOME/.config}/patina-player-release/minisign.key"
gh secret set LASTFM_API_KEY --repo "$repo"
gh secret set LASTFM_SHARED_SECRET --repo "$repo"
```

For a password-protected signing key, also run:

```sh
gh secret set MINISIGN_PASSWORD --repo "$repo"
```

The build receives the two Last.fm variables. The signing step receives the minisign secrets and verifies every signature with the public key in the tagged checkout. GitHub supplies the release job's repository token automatically.

## Try Windows and macOS packages without a release

Push the commit to a branch whose name starts with `packages/`. This builds and tests both packages and creates no release:

```sh
git push origin HEAD:packages/try-1
```

The packages are attached to the run under **Actions → Windows and macOS packages**. Anyone signed in to GitHub can download them. Their version ends in `-dev.<run number>`, and they contain no Last.fm keys. Delete the branch afterwards with `git push origin --delete packages/try-1`.

Once the workflow is on the default branch, you can also run it by hand for any branch. Tick **sign** to test signing:

```sh
gh workflow run desktop-packages.yml --ref BRANCH -f sign=true
```

The run keeps its screenshots and app output as `proof-windows`, `proof-macos-arm64` and `proof-macos-x86_64`. Look at the screenshots. GitHub's Windows runners have no graphics card. If the app cannot start with the system's own OpenGL, the test says so in the run summary and repeats with Mesa's software driver. In that case only a real PC can show that it works with a normal graphics driver. Follow the [Windows](TESTING-WINDOWS.md) and [Mac](TESTING-MACOS.md) checklists for that and for everything else a runner cannot check, such as sound.

## Windows and macOS signing (optional)

Packages are unsigned until these secrets exist. Nothing else has to change. Add them with `gh secret set NAME --repo "$repo"`, as above.

**Windows** uses [Azure Artifact Signing](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart), a paid Microsoft service. Check that page for the countries it accepts; the rules for companies and individuals differ. The step runs when `AZURE_CLIENT_SECRET` is set.

| Secret | Value |
| --- | --- |
| `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` | An app registration with the Artifact Signing Certificate Profile Signer role |
| `AZURE_SIGNING_ENDPOINT` | The region's address, such as `https://eus.codesigning.azure.net` |
| `AZURE_SIGNING_ACCOUNT`, `AZURE_SIGNING_PROFILE` | The signing account and certificate profile names |

The app and the installer are signed. The uninstaller inside the installer is not. SmartScreen can keep warning about a newly signed app until enough people have used it.

**macOS** needs a paid Apple Developer Program membership. The first two secrets sign the app; the last three have Apple notarise it. Both are needed to remove the warning.

| Secret | Value |
| --- | --- |
| `APPLE_CERTIFICATE` | A Developer ID Application certificate with its key, exported as `.p12` and base64-encoded |
| `APPLE_CERTIFICATE_PASSWORD` | The password of that `.p12` |
| `APPLE_API_KEY` | The contents of an App Store Connect API key (`.p8`) |
| `APPLE_API_KEY_ID`, `APPLE_API_ISSUER` | The key's ID and the issuer ID shown beside it |

Without a certificate the app has an ad-hoc signature, which Apple silicon requires before it runs anything. macOS remembers permissions by signature, so each unsigned update can ask again for local network and keychain access.

## Cut a release

Start from the reviewed commit that passed Native CI. Set the tag to the version you intend to ship. The release scripts apply that version to the package manifests and lockfile in each build checkout.

```sh
tag=v0.1.0
git tag -a "$tag" -m "Patina Player $tag"
git push origin "$tag"
```

Follow **Actions → Release**. To start the workflow manually for an existing tag, run:

```sh
gh workflow run release.yml --ref "$tag"
```

## Review and publish

After all install checks pass, the workflow creates a draft containing the AppImage, DEB, RPM and binary tarball for each Linux architecture, the Windows installer, the macOS disk image, one source tarball, `SHA256SUMS`, and a `.minisig` for each of those files. The binary tarballs contain the corresponding DEB and its license.

Open the draft from **Releases** and review the notes and assets. The workflow marks tags such as `v0.1.0-rc1` as prereleases. Check the prerelease setting on drafts created by older workflow versions. To verify the downloads using your trusted checkout, run:

```sh
assets=$(mktemp -d)
pubkey="$PWD/packaging/minisign.pub"
gh release download "$tag" --dir "$assets"
(cd "$assets" && minisign -V -p "$pubkey" -m SHA256SUMS && sha256sum -c SHA256SUMS)
```

Before publishing the first release with Windows and macOS files, complete both hands-on checklists. Then update the opening line of the README, which still calls Patina a Linux player.

When ready, click **Publish release** in the draft, or publish it explicitly with:

```sh
gh release edit "$tag" --draft=false
```
