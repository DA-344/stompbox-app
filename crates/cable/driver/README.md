# The virtual microphone driver

Version 0.2.0 of [UnitraMic](https://github.com/unitra-ai/Unitra.Mic.Driver), unchanged. What is played into its speaker
comes out of its microphone. MIT licensed, see `LICENSE` and `THIRD_PARTY_NOTICES.md`, which must be shipped with the app.

Microsoft signed these exact files, so they can't be edited, not even the names in the `.inf`. The app renames the
devices after installing them. To update, take the files from `UnitraMic-signed-x64.zip` in their releases, and check
with `Get-AuthenticodeSignature` that the signer is still "Microsoft Windows Hardware Compatibility Publisher".

SHA-256 of the 0.2.0 zip: `7fc659c744e2e8d4e783c138d363dc6ad967e9a059d3ee5dd9359305d9f51383`
