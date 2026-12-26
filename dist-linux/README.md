# dist-linux

Static Linux builds of the `sarvam-studio` server, bundled into the app so **Export** can write
container images. They are build outputs and are not committed.

- Locally: `./scripts/build-linux.ps1` (needs `cargo-zigbuild` and zig; see the script).
- Releases: built by `.github/workflows/release.yml`.

Without them the app still builds and runs; Export skips the images and says so.
