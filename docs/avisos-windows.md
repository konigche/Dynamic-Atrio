# Avisos de Windows on the island

Windows lets an app read other apps' notifications (WhatsApp, Telegram...)
only when it has a package identity and the `userNotificationListener`
capability. Upstream gets one from the Microsoft Store package
(`installer/msix`). Dynamic Atrio isn't in the Store, so the installed
`poni.exe` gets its identity from a **package with external location**
(a "sparse package", `installer/sparse/AppxManifest.xml`):

- The package holds only its manifest and three images. Registered with
  `Add-AppxPackage -ExternalLocation <folder>`, Windows gives its identity to
  the `poni.exe` in that folder, because the exe's own manifest
  (`crates/poni/res/poni.manifest`, the `msix` element) names the same
  package, publisher and application id.
- The exe is still installed, started and updated as before: Run value,
  `%LOCALAPPDATA%\DynamicAtrio`, no file or registry virtualization
  (`unvirtualizedResources`), no Start entry of its own (`AppListEntry="none"`).
  A copy run from anywhere else (a test exe in Documents) has no identity and
  simply offers no Avisos tab.
- In the code, `autostart::identity()` (any package) turns the Avisos tab
  on; `autostart::packaged()` (only the Store package) keeps choosing the
  startup task, no Downloader and no updates.
- Without the package registered, Windows ignores the `msix` element.

## Making the package

```
python tools/make_sparse.py dist/sparse-layout
makeappx pack /nv /o /d dist\sparse-layout /p dist\DynamicAtrio-avisos-unsigned.msix
osslsigncode sign -certs atrio-avisos.crt -key atrio-avisos.key \
  -in dist/DynamicAtrio-avisos-unsigned.msix -out dist/DynamicAtrio-avisos.msix
openssl x509 -in atrio-avisos.crt -outform der -out dist/DynamicAtrio-avisos.cer
```

`makeappx` comes with the Windows SDK (on GitHub's Windows runners too);
`signtool sign /fd SHA256` signs as well as osslsigncode. Pack with makeappx,
not as a plain zip: Windows refused a package zipped by hand (0x8007000B,
"Package could not be opened", and a signature that "did not verify"), while
makeappx's (ZIP64, data descriptors) registers.

The certificate's subject must be exactly the manifest's Publisher,
`CN=RA Studio Dynamic Atrio`, with the code signing usage. It is a
self-signed certificate: its key never goes in this repository (Rafael's
copy lives with the project files). The package's Version changes only when
its manifest does; the island's version doesn't touch it.

## Installing it

The installer does it (`installer/poni.nsi`, section "Leer avisos de Windows",
on by default): it puts `installer/sparse/DynamicAtrio-avisos.msix`, its `.cer`
and `tools/avisos-windows.ps1` in `<install folder>\avisos` and runs the script
with `-Registrar <install folder>`: the certificate and the registration below,
nothing else. If it fails (an old Windows, the admin question declined) the
island installs anyway, without the Avisos tab. A silent update leaves the
section out: the registration stays for the folder.

The signed package and its certificate are committed in `installer/sparse/`.
Re-sign and commit both whenever `AppxManifest.xml` changes (above); the key
stays out of the repository. CI's installer check registers it on a real
Windows and reads the island's log for the identity.

### By hand

`tools/activar-avisos.cmd` (double click), next to `avisos-windows.ps1`,
`DynamicAtrio-avisos.msix`, `DynamicAtrio-avisos.cer` and the newest
`DynamicAtrio-X.exe`:

1. Trusts the certificate for this user (`Cert:\CurrentUser\TrustedPeople`;
   if Windows wants it for the whole PC, it asks for admin once and puts it in
   `LocalMachine\TrustedPeople`).
2. Closes the island the way the installer does and copies the exe to
   `%LOCALAPPDATA%\Programs\DynamicAtrio\poni.exe` (the installer's folder).
3. Registers the package for that folder (removing an older registration
   first) and opens the island, which moves "Start with Windows" to itself.

Then the Avisos tab asks Windows' own question once. Run it again with each
new island exe. `-Quitar` removes the identity; the uninstallers remove it too.

Cost: nothing new at rest. The listener is Windows' own event (no polling),
as in the Store copy.
