# INZONE updates

`update.json` is the release manifest INZONE checks when
`INZONE_UPDATE_URL` points here:

    https://falcoraxyz.github.io/INZONE/update.json

It names the newest version, where its installer is, its SHA-256 and a note.
The installer itself is a release asset, not a file in this repository.

To publish a new version:

1. Build it: `.\windows-setup\build.ps1`
2. Upload the installer as a release asset:
   `gh release create vX.Y.Z INZONE-Setup-X.Y.Z.exe --title "INZONE X.Y.Z" --notes "..."`
3. Put its URL and hash in `update.json`
   (`(Get-FileHash INZONE-Setup-X.Y.Z.exe -Algorithm SHA256).Hash`), commit and push.

Nothing is sent anywhere unless `INZONE_UPDATE_URL` is set.
