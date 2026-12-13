# 06 — Known limitations & next steps

Honest limits (plan §24): missing data is shown as unknown/estimated,
never invented.

## Collection limits

- ETW is header-only for Kernel-Process (no TDH payload decode yet);
  payload marks `payload_decoded:false`. ETW can lose events under load;
  lost events/buffers are counted and surfaced.
- IP Helper gives snapshots, not a complete change log; short-lived
  connections can be missed between polls. Byte counts are not exposed by
  the tables and stay 0/unknown. DNS hostnames are not observed; port-53
  activity is labelled inferred with `hostname:null`.
- Process command line is not read (PEB access deferred); signer/hash are
  best-effort and absent for protected processes.
- File events have unknown process attribution (notify has no PID);
  per-process file I/O needs ETW/minifilter. USN journal not implemented.
- Registry watcher covers configured keys; previous values come from
  snapshot diff. Service transitions are poll-observed.
- WFP observation needs audit policy for net events; packet capture is
  pktmon-based, off by default, metadata only — no HTTPS decryption.
- Sysmon adapter is read-only and optional; never changes Sysmon config.
- Devices/sessions/power system intelligence is partial (snapshot only).
- GPU metrics are not collected; the UI card says so.

## Product limits

- AI evidence validation is a citation heuristic; adapters untested
  against live endpoints. Cloud AI off by default, consent + redaction
  required. Detection execution-hour rule uses UTC hours.
- Control engine builds WFP filters user-mode only (no kernel callout
  driver, plan §6.3); apply/rollback verified by compile + state-machine
  tests, not on a live machine. Desktop approval token is a placeholder
  string the service must replace with its single-use token flow.
- UI polls (3 s) instead of subscribe streaming; process icons are
  initials avatars; per-metric sparkline history is partial.
- Release artifacts unsigned; WiX installer is a skeleton, not built;
  update mechanism verifies manifests but has no hosted channel yet.
- DuckDB bundled build is slow; analytics import is snapshot-based.

## Next ready tasks

1. Real-Windows verification pass (doc 05 checklist) + fix round.
2. ETW TDH payload decoding; DNS client provider; command-line capture.
3. Subscribe streaming to UI; per-metric history; real process icons.
4. Single-use approval token issuance in service + UI wiring.
5. Installer build + signing when a certificate exists; update channel.
6. Performance measurement vs §17 targets on reference hardware.
