# Orbit

A small sync service for notebooks: devices push changes, the server merges them, and every device ends up with the same text.

## How a sync works

```mermaid
flowchart TD
  A[Device] -->|push changes| B[Sync API]
  B --> C[Merge per field]
  C --> D[(Store)]
```

## Status

| Area | State | Owner |
|---|---|---|
| Sync API | Stable | Platform |
| Offline queue | Beta | Mobile |
| Encryption | In design | Security |

## Try it

```python
from orbit import Client

client = Client("https://sync.example.com", token="...")
client.push("notes/todo.md", "- [x] write the docs\n")
```

- [x] Conflict resolution per field
- [x] Exponential back-off with jitter
- [ ] End-to-end encryption
