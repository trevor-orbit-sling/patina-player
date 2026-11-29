# Releasing Patina Player

GitHub Actions builds x86_64 and aarch64 packages on native runners using the Ubuntu 24.04 release container (glibc 2.39, PipeWire 1.0). Supported systems are Ubuntu 24.04+, Debian 13+, Fedora and Arch. The workflow installs the packages and launches the player on Ubuntu 24.04, Debian trixie and Fedora latest on both architectures. On x86_64 it also builds the binary AUR recipe with an unprivileged Arch Linux user, then installs and launches the resulting package.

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

After all install checks pass, the workflow creates a draft containing the AppImage, DEB, RPM and binary tarball for each architecture, one source tarball, `SHA256SUMS`, and a `.minisig` for each of those files. The binary tarballs contain the corresponding DEB and its license.

Open the draft from **Releases** and review the notes and assets. The workflow marks tags such as `v0.1.0-rc1` as prereleases. Check the prerelease setting on drafts created by older workflow versions. To verify the downloads using your trusted checkout, run:

```sh
assets=$(mktemp -d)
pubkey="$PWD/packaging/minisign.pub"
gh release download "$tag" --dir "$assets"
(cd "$assets" && minisign -V -p "$pubkey" -m SHA256SUMS && sha256sum -c SHA256SUMS)
```

When ready, click **Publish release** in the draft, or publish it explicitly with:

```sh
gh release edit "$tag" --draft=false
```
