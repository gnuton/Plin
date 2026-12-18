# Open Tables Test Fixtures

Everything in this directory is **non-production test data**. No file here may
be used for the production feed ID `plin-open-tables` or production endpoints.

- `keys/test-key-2026-01.json`, `keys/test-key-2026-02.json`: committed
  Ed25519 test keypairs marked `"test_only": true` with `"private_key"` seeds.
  The second key exercises key-rotation overlap tests. These private keys are
  test-only fixture material and are never production keys; trust-store loading
  rejects private material outside `feed/fixtures/keys/`.
- `unsigned-feed.json`: unsigned schema-1 fixture for the `plin-feed-sign`
  helper and documentation examples.
- `valid-feed.json`: `test.open-tables` fixture signed by
  `test-feed-key-2026-01`. Its URLs point at `example.org`; it is validated
  with `--keys-dir feed/fixtures/keys` and is rejected by the embedded
  production key ring. Tests never make live network requests for it.

Feed tests use injected transports and a local loopback fixture server only.
