# Fuzz seed corpus for `fuzz_ssh_config`

Hand-crafted seed inputs that exercise ssh config features added after the
initial fuzz harness was written in v2.8.1. Libfuzzer mutates from this
corpus, so good seeds dramatically accelerate coverage of the new write
paths.

Covered features:

- `01_vault_ssh_basic.conf` — `# purple:vault-ssh` comment + `CertificateFile`
- `02_match_block_with_cert.conf` — Match block with its own CertificateFile
- `03_include_chain.conf` — multiple `Include` directives with glob
- `04_provider_metadata.conf` — `# purple:provider`, `provider_tags`, `meta`,
  `stale`, `tags`, `vault-ssh` all on one host
- `05_pattern_and_wildcard.conf` — `Host *`, `Host *.example.com`, concrete
- `06_crlf_and_tabs.conf` — tab indentation, `=` separator, inline comments,
  unknown directives
- `07_crlf_line_endings.conf` — real CRLF (written as bytes, do not edit in
  an LF-normalizing editor)
- `08_empty_and_comments.conf` — global comments, blank separators, single
  host
- `13_match_criteria.conf`: Match criteria with negation, comma lists, a
  quoted exec, the `=` and glued `host=` forms, an inline comment and a tab
  indent
- `14_provider_port_marker.conf`: `# purple:provider_port` next to a matching
  Port, a Port set by hand, values that are not a port and a tab indent
- `15_host_line_whitespace.conf`: Host lines holding a carriage return, a
  vertical tab or a no-break space, each next to a host with the plain name,
  plus a tab-separated multi-alias line
- `16_marker_updates_in_place.conf`: `# purple:*` markers above regular
  directives, duplicate markers, a marker with its own indent and bare
  markers without a value
- `17_inherited_port.conf`: a Port from a pattern and from a Match block, an
  explicit `Port 22` under a pattern with another port, two blocks for one
  alias and a pattern Port that is out of range
- `18_tag_and_match_tagged.conf`: `Tag` above the first section, quoted, with
  `=` and repeated, next to `Match tagged` with a pattern list, a negation,
  the empty string and a tag from a block that may apply, each with
  `# purple:tags`
- `19_shared_line_forwards_and_pattern_tags.conf`: a shared Host line above
  and below the own block of one of its aliases, each with forwards, pattern
  blocks with `# purple:tags` and provider markers with padded values and a
  pair without a key

## Running the fuzzer

```bash
# One-time: copy seeds into the libfuzzer corpus directory.
mkdir -p fuzz/corpus/fuzz_ssh_config
cp fuzz/seed_corpus/fuzz_ssh_config/*.conf fuzz/corpus/fuzz_ssh_config/

# Run for 5 minutes (adjust -max_total_time).
cargo +nightly fuzz run fuzz_ssh_config -- -max_total_time=300
```

The `fuzz/corpus/` directory is gitignored. The seed corpus in this
directory is committed so every contributor starts from the same baseline.
