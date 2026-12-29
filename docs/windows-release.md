# Windows releases for Commit Bird

Build the reviewed release commit from `main` on Windows x64. Record its full Git revision. Use the Rust MSVC toolchain, Windows SDK signing tools, Node and the root npm dependencies. The separate voice room helper is outside this package.

The installer bundles Node with the Cursor helper and needs the matching Node license. Some Windows installations omit `LICENSE` beside `node.exe`. If packaging reports a missing runtime license, extract the official Windows x64 ZIP for your Node version, verify it against the release checksums, and run the packager with the extracted executable. Keep `LICENSE` beside it. For example, after `npm ci` in the repository root, run `& 'C:\tools\node-v24.11.1-win-x64\node.exe' scripts/package-windows.cjs` with your extracted path. Add `--sign` for a signed build.

## Sign the package

Use a trusted Windows code-signing certificate backed by its private key in the Personal store. Set `COMMIT_BIRD_CERT_SHA1` to its 40-character thumbprint in the build shell. The default store is `CurrentUser`. For the machine store also set `COMMIT_BIRD_CERT_STORE=LocalMachine`. Keep keys, passwords and binaries out of the repository.

```powershell
npm ci
node scripts/package-windows.cjs --sign
```

The packager signs a copy of the desktop executable, the NSIS uninstaller before embedding it, and the final setup. It uses SHA-256 and RFC 3161 timestamps. Each [SignTool](https://learn.microsoft.com/windows/win32/seccrypto/using-signtool-to-sign-a-file) check must succeed. The installer bundles the locked Cursor SDK with the Node runtime. The output goes to `rust/target/release/signed/CommitBird-<version>-Setup.exe`. Stop on any build error, even if an older file exists there.

## Check the exact file on a fresh Windows desktop

Copy the signed setup, [test script](../scripts/test-windows-installer.ps1) and [runtime inventory checker](../scripts/helper-inventory.cjs) to the same directory on a clean, disposable Windows machine. The test runs the checker with the installed Node runtime. For the optional unsigned reinstall test also copy [the profile fixture](../scripts/windows-profile-fixture.ps1) beside the script. Use the public thumbprint of the signing certificate. The test computer needs no private key. Substitute the current version.

```powershell
./test-windows-installer.ps1 -Installer ./CommitBird-0.1.0-Setup.exe -Thumbprint $env:COMMIT_BIRD_CERT_SHA1
```

The test refuses to replace an existing installation. It checks the signer and timestamp on all three executables, installs under the current account, verifies the Start menu and Windows uninstall entry, renders onboarding with sample data and removes the app. Keep the resulting `.exe.tested.json` file for the download check. A successful test leaves no installed copy.

For a **local unsigned preview** omit `--sign` when packaging, use the setup directly under `rust/target/release/` and pass `-UnsignedPreview` to the test. This mode cannot produce a release report.

### Hosted test option

Dispatch the [Windows installer workflow](../.github/workflows/windows-installer.yml) on the reviewed revision. Matching pull requests also run the preview path. An ordinary push to `main` does not run the installer check.

- With the repository variable `COMMIT_BIRD_CERT_SHA1`, it downloads the matching signed candidate from the project's GitHub release for the Rust version. The runner must be able to read that asset. It uploads the test report on success. Use a release candidate accessible to the runner or test locally on a clean VM before making the stable release public.
- Without the variable, it builds an unsigned preview on one runner and tests on a second, fresh runner. The unsigned artifact is retained for one day. This checks packaging and leaves the official download unchanged.

Pull requests always use the unsigned path. The preview workflow runs `node scripts/package-windows.cjs --verify-preview`. This replaces sensitive variables with a random test marker in the packager, scans the app, icon and helper tree before compression, and checks the setup file before upload. Only the exact installer version from Cargo is eligible for upload. The guard rejects private configuration files, links and literal marker matches. Run the same command on a clean Windows checkout to reproduce a failed check. Preview verification and signing are separate modes.

On hosted previews, the installer test adds `-ExerciseReinstall` to `-UnsignedPreview`. It requires an absent roaming Commit Bird profile. It tests repair of a missing icon, uninstalls, reinstalls, verifies the installed app again and uninstalls a second time. Four synthetic profile files remain for the disposable runner to discard. Only use this switch in a disposable account. Run `./tests/windows-profile-fixture.ps1` in PowerShell 7.3 or newer to check the fixture alone in a temporary folder.

## Connect the public release

Publish the exact tested installer in the project's [GitHub Releases](https://github.com/gabrielmendes98/commit-bird/releases) under a stable tag such as `v0.1.0`. Protect published assets from replacement. Keep the version, tag and filename consistent. Confirm permission to use [OpenAI's marks](https://openai.com/brand/) in promotional materials before publishing the page.

Run the following commands from the repository root on Windows with the matching publisher thumbprint set and no `VITE_DOWNLOAD_*` overrides.

```powershell
npm --prefix site ci
./scripts/connect-windows-release.ps1 -Report ./CommitBird-0.1.0-Setup.exe.tested.json
npm --prefix site run build
```

The connector checks the public GitHub asset URL, version, size and SHA-256 digest, then downloads it and checks the digest, Windows signature, publisher and timestamp. It only updates [the site's release metadata](../site/src/content/windows-release.json) after all checks pass. Review that file, check the direct download, platform picker, retry link and release notes, then submit the verified metadata to `main` with the installer test report reference. Until the first release is verified the default download is the source archive.
