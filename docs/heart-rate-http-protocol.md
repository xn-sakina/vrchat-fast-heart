# Local Heart Rate HTTP Protocol v1

This document defines a product-independent protocol for sending the latest heart-rate measurement from a local producer to a local receiver. Any application may implement either side.

## Scope and terminology

- **Producer**: reads heart rate from BLE or another sensor and sends it over HTTP.
- **Receiver**: exposes the local HTTP endpoint and consumes the latest value.
- **Protocol version**: `1`.
- **Service identity**: `heart-rate-receiver`.

The protocol is deliberately local-only. It provides discovery and liveness, not authentication, encryption, history synchronization, or remote transport.

## Network boundary and port discovery

The receiver MUST bind only to the IPv4 loopback address `127.0.0.1`. It MUST NOT bind this unauthenticated endpoint to `0.0.0.0`, a LAN address, or a public interface.

The reserved discovery range is five ports, in ascending order:

```text
49670, 49671, 49672, 49673, 49674
```

When enabled, the receiver attempts to bind the first available port in that range. When enabled, the producer probes the same five ports in ascending order. A TCP connection, an available HTTP server, or an arbitrary HTTP success is not sufficient discovery: a port is selected only after it returns the exact success response defined below. If multiple compatible receivers are running, the producer selects the first matching receiver in ascending port order (therefore the matching receiver on the lowest port) and reports only to that receiver until it is considered offline.

After probing all five ports without success, the producer SHOULD wait 2 seconds and scan the complete range again. Discovery continues until disabled or the process exits. A UI SHOULD warn after roughly 10 seconds without a receiver, but the warning MUST NOT stop discovery.

## Request

The producer sends:

```http
POST /api/v1/heart-rate HTTP/1.1
Host: 127.0.0.1:<selected-port>
Content-Type: application/json
```

The body is exactly one JSON object:

```json
{"protocol_version":1,"heart_rate":72}
```

or, when the producer is online but has no fresh sensor measurement:

```json
{"protocol_version":1,"heart_rate":null}
```

Request fields:

| Field | Type | Required | Meaning |
| --- | --- | --- | --- |
| `protocol_version` | integer | yes | MUST equal `1`. |
| `heart_rate` | unsigned integer `0..65535` or `null` | yes | Latest fresh BPM, or no fresh measurement. |

Receivers SHOULD reject missing fields, unknown fields, wrong JSON types, unsupported versions, and bodies that are not JSON objects. Producers MUST NOT add fields to a v1 request.

## Success response and discovery identity

A request is accepted only when all of the following are true:

1. HTTP status is exactly `200 OK`.
2. The response body is valid JSON with exactly the three fields below and no additional fields.
3. Every field has the exact value and type shown.

```json
{"service":"heart-rate-receiver","protocol_version":1,"accepted":true}
```

Response fields:

| Field | Exact v1 value |
| --- | --- |
| `service` | string `heart-rate-receiver` |
| `protocol_version` | integer `1` |
| `accepted` | boolean `true` |

Redirects MUST NOT be followed during discovery or reporting. Any redirect, non-200 status, malformed body, extra/missing field, or mismatched value is a failed request and MUST NOT establish a session.

The producer MUST bound the response body it reads. The v1 producer limit is 4 KiB; a larger declared or received body is rejected before JSON protocol validation. Reading and validation remain inside the same total request deadline.

For a valid request that cannot be accepted, the receiver SHOULD use an appropriate non-200 status and MAY return an implementation-specific error body. Producers do not rely on the error body.

## Reporting, liveness, and reconnection

The successful discovery request also carries the current measurement and counts as the first report. After discovery, the producer sends the latest value to the selected port once per second. Only one request needs to be in flight at a time; missed interval ticks SHOULD be skipped instead of accumulated.

Recommended producer timing for v1:

- TCP connect timeout: 300 ms.
- Total deadline covering connect, request upload, response headers, response body, and JSON parsing: 750 ms.
- Reporting interval: 1 second.
- Disconnect threshold: 3 consecutive failed or invalid responses.
- Full-range discovery backoff: 2 seconds.

A successful accepted response resets the consecutive-failure counter. After 3 consecutive failures, the producer considers the receiver offline, discards the selected port, and restarts discovery from port `49670`. The producer continues indefinitely while its HTTP reporting switch is enabled.

The receiver MUST consider the producer offline when no valid request has arrived for at least 5 seconds. It SHOULD recover immediately on the next valid request.

Every network operation MUST have a finite deadline. Enabling only one side, stopping either process, a hung port, or a colliding local service must not permanently block either application.

## `null`, numeric zero, and unavailable state

The wire values have distinct meanings:

- `heart_rate: null`: the producer is reachable, but it currently has no fresh sensor value. This is also the heartbeat used while BLE is disconnected or stale.
- `heart_rate: 0`: an explicit numeric measurement of zero. Producers MUST use `null`, not zero, to represent missing data.
- No accepted request within the receiver's offline timeout: the producer/connection is unavailable.

If a receiver exposes a numeric-only metric, it SHOULD map `null` to numeric fallback `0` while keeping a separate validity/availability flag. An unavailable connection should remain distinguishable from this online-but-empty state; for example, a UI may show `-` while offline and `0` while online with `heart_rate: null`.

## Lifecycle

No shutdown request is defined. On normal shutdown, each side cancels its outstanding request/server work and waits for owned tasks within a bounded timeout. On crash or forced process termination, loopback sockets close with the process; the peer detects failure through the rules above. Implementations must not require helper child processes for this protocol.

## Compatibility policy

The tuple below defines v1 interoperability:

```text
127.0.0.1 + ports 49670..49674
POST /api/v1/heart-rate
service = heart-rate-receiver
protocol_version = 1
```

The service identity is stable and product-independent. Renaming an application does not change it.

Additive JSON changes are breaking changes because v1 requires strict unknown-field rejection. Any change to fields, types, meanings, endpoint behavior, or success identity requires a new protocol version. A multi-version receiver may expose versioned endpoints and identities concurrently; a v1 producer accepts only the exact v1 contract in this document.

## Security considerations

Loopback limits network exposure but is not an authentication boundary between local processes. The `heart-rate-receiver` identity only prevents accidental selection of an unrelated service on a colliding port; it is not authentication. Any local process may probe the ports, impersonate a receiver, or submit heart-rate values.

Receivers SHOULD:

- bind only to `127.0.0.1`;
- limit request body size;
- apply the short request deadline and inexpensive JSON parsing;
- avoid logging heart-rate history unless the user expects it;
- avoid returning secrets or internal diagnostics in responses.

Use a separately designed authenticated and encrypted protocol if heart-rate data must cross a machine boundary.
