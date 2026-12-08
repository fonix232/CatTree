# CatTree alpha repository for Arch and CachyOS

This feed contains the prebuilt `cattree` package for x86_64 and for
Arch Linux ARM (aarch64). It follows tagged CatTree alphas. A compatible
Kyty installation is separate; ARM packages are launcher builds, not a
claim of native ARM Kyty support.

Download the repository key and check its fingerprint:

```sh
curl -fsSLo cattree-repo.asc https://fonix232.github.io/CatTree/cattree-repo.asc
gpg --show-keys --fingerprint cattree-repo.asc
```

The primary fingerprint must be `409E 11C7 8548 3BF6 878B A164 9E80 7BE0 CFA6 A02C`.
If it matches, trust it for pacman:

```sh
sudo pacman-key --add cattree-repo.asc
sudo pacman-key --lsign-key 409E11C785483BF6878BA1649E807BE0CFA6A02C
```

Append this block to `/etc/pacman.conf`:

```ini
[cattree-alpha]
SigLevel = Required TrustedOnly
Server = https://fonix232.github.io/CatTree/arch/$arch
```

Install with `sudo pacman -Syu cattree`. After that, normal `pacman -Syu`,
`yay -Syu`, and `paru -Syu` include CatTree. No AUR account or helpers are
required. Do not disable signature verification. If the key changes, verify
the new fingerprint against an independently trusted announcement before
updating the local trust.
