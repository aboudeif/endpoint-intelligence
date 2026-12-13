# AI policy

- Local-first: raw telemetry stays on the machine by default (plan §2.5).
- Cloud AI requires explicit user consent (`ai_cloud_enabled`) and every
  outbound message passes the privacy redactor (paths, usernames, IPs,
  e-mail addresses) before sending (§11.3, §11.4).
- Evidence rules (§11.6): claims cite evidence ids; observations are
  separated from inferences; missing data is stated; correlation is not
  causation; deviation from baseline is never presented as proof of
  harmful intent.
- Tool permissions (§11.8): read-only tools only. Control actions require
  separate authorization outside the AI layer (§12); the AI has no shell,
  SQL, firewall, process-control or policy tool.
- Prompt export (§11.7): generated prompts are copyable/exportable so the
  user can run them in any model; the same evidence rules are embedded.
