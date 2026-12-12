# Paks

| Fact | Status |
|---|---|
| Pak v11 entry record: the 20-byte SHA1 in an entry's own header (bytes 28-48 of the full FPakEntry) hashes the first `size` stored bytes as stored, still encrypted when the entry is, not the decrypted bytes nor the 16-byte aligned span; the encoded index form drops it. | Y, all 97,068 stored entries of pakchunk0 |
