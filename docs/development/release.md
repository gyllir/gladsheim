# Release

Versions follow the form `0.1.0-alpha.1`. A tag is the version with a
leading `v`. Published releases are immutable, so check everything first.

1. Set the version in `Cargo.toml` and `core/Cargo.toml`, run
   `cargo build` and update the download address in
   [the installation guide](../install.md#start-from-a-pilot-zip).
   Merge after the pilot verification is green.
2. Run the workflow **Build release packages** on `main`. It builds the
   three ZIPs and runs the offline demo from each one. Follow the
   installation guide with these files on real machines.
3. Sign the tag on the tested commit and push it. The workflow builds
   again, compares the tag with the version and attests the ZIPs.

   ```sh
   git -c gpg.format=ssh -c user.signingkey=RELEASE_KEY.pub tag -s v0.1.0-alpha.1 -m "Gladsheim v0.1.0-alpha.1"
   git push origin v0.1.0-alpha.1
   ```

4. Download the artifact `release` of that run. Create a draft
   pre-release with its files, verify the ZIPs once more, then publish.

   ```sh
   gh release create v0.1.0-alpha.1 --draft --prerelease --verify-tag --notes-file NOTES.md release/*
   ```

## Verify a tag

The [release signer](../release-signers) has the Ed25519 fingerprint
`SHA256:mfVBhSL2VTuT8GTUr5NuGBeXzZt20B+v8PxXktqiQVA`. Take the file from a
trusted copy and confirm the fingerprint through another channel.

```sh
git -c gpg.ssh.allowedSignersFile="$PWD/docs/release-signers" verify-tag v0.1.0-alpha.1
```
