# Spike S3: reaching valet from Docker Desktop and Apple container

*Date: 2026-12-05. Status: done for Docker Desktop; the Apple container half was not
run (Karl, 2026-12-05: skipped for now; the hand check below is kept for when it is). Outline: [`../PLAN.md`](../PLAN.md), M3. Feeds: M3's listener scope (PRD F1,
F11, S8; D10 in [`../architecture.md`](../architecture.md)). Board: #24.*

## Question

Karl named two sandboxes valet should serve on this Mac: **Docker Desktop** containers
and **Apple `container`** containers. M3's outline plans three kinds of further listener
(an interface address, TLS, a Unix socket) without knowing which of them these sandboxes
need. Four questions:

1. **Docker:** does a container reach valet's existing listener on the Mac's
   `127.0.0.1` through `host.docker.internal`? Which `Host` does valet see, and does
   listing it pass the Host check (F11)? Do streams arrive chunk by chunk, and does a
   client that gives up close valet's upstream call?
2. **Docker:** is the Mac's `127.0.0.1` reachable from a container as `127.0.0.1`
   (expected: no; it is the container's own)?
3. **Apple `container`:** is the Mac's `127.0.0.1` reachable at all? Does a valet
   listener on the container network's gateway address work, and does that address
   exist when no container runs (so: can valet bind it at login)?
4. **Both:** can a Unix socket on the Mac be passed into a container and used?

## Method

The real `valet` binary (`cargo build` at `52af81c`, the M2 code plus #23), so the Host
check, the pipeline and streaming are valet's own, in front of
[`s3-sandbox-reachability/fake_upstream.py`](s3-sandbox-reachability/fake_upstream.py),
a stand-in for OpenRouter on `127.0.0.1:18091`: 20 SSE chunks 0.25 s apart, and a log
line when its client goes away mid-stream. No OpenRouter calls. Config:
[`s3-sandbox-reachability/valet.toml`](s3-sandbox-reachability/valet.toml) (listener
`127.0.0.1:18090`, token `test`). The client in every container is the
`curlimages/curl` image.

For question 4, [`s3-sandbox-reachability/unix_http.py`](s3-sandbox-reachability/unix_http.py)
serves HTTP on a Unix socket, standing in for a socket listener valet does not have.

## Results: Docker Desktop (run by Claude, 2026-12-05)

Docker Desktop 4.99.0 (engine 29.9.3), macOS 27.0.1.

| Step | Command (in a container unless noted) | Result |
|---|---|---|
| D1 | From the Mac: `curl http://127.0.0.1:18090/v1/chat/completions` with the token | 200, fake body: the setup works |
| D2 | `curl http://host.docker.internal:18090/v1/chat/completions`, with `hosts = ["127.0.0.1:18090"]` | **421** `misdirected_host`, "use 127.0.0.1:18090". valet logged `refused: Host not accepted host="host.docker.internal:18090"`. The container *reaches* a service bound to the Mac's loopback; only the Host check stops it |
| D2b | `curl http://127.0.0.1:18090/v1/models` | curl exit 7 (connection refused): the container's own loopback, as expected |
| D3 | As D2, with `hosts = ["127.0.0.1:18090", "host.docker.internal:18090"]`, not streamed | **200**, fake body; access log `client="sandbox" model="test/model" status=200` |
| D3s | Same, `"stream": true`, each line timestamped on arrival inside the container | Chunk by chunk: `n=0` 09:41:08, `n=1`,`n=2` 09:41:09, `n=9` 09:41:11, `n=19` and `[DONE]` 09:41:13, matching the upstream's 0.25 s pace |
| D4 | Streamed, `curl -m 1.5` (client gives up) | 6 chunks received; the fake upstream logged `CLIENT DISCONNECTED after 8 chunks` 1.77 s after the request started, so valet dropped its upstream call within about a chunk of the client leaving (F7) |
| D5 | `unix_http.py` on `/private/tmp/…/sock/valet.sock`; `docker run -v <dir>:/run/valet … curl --unix-socket /run/valet/valet.sock` | curl **exit 7**; same with the socket file mounted directly. From the Mac the socket answers |
| D5c | As D5, socket under `/Users/karl/Projects/valet-proxy/target/s3sock` | The socket file **is visible** in the container (`srwxr-xr-x … valet.sock`), but connecting fails (exit 7); the server saw nothing. Docker Desktop's file sharing carries the file, not the connection |

The fake upstream also printed a Python `ConnectionResetError` traceback after D4: the
keep-alive connection valet held to it was reset when the stream was cut. That is the
stand-in's noise, not valet's.

**Docker answers.**

1. **Yes.** `host.docker.internal` reaches valet's existing `127.0.0.1` listener; valet
   sees `Host: host.docker.internal:<port>` and no `Origin`; listing that host is all it
   takes. Streaming and cancellation behave as on the Mac.
2. As expected: a container's `127.0.0.1` is its own.
3. (Apple container, below.)
4. **No for Docker Desktop:** a bind-mounted host socket is visible but cannot be
   connected to.

Listing `host.docker.internal` does not weaken the DNS-rebinding defence (F11): `.internal`
is reserved for private use, so no public site can make a browser send that `Host` to
the Mac's loopback. Every container on this Mac can reach valet that way, but each still
needs a token, and containers are not browsers (no `Origin`), so a client for them is a
local one (`origins = []`).

## Hand check: Apple `container` (not run)

*Skipped on 2026-12-05 (Karl). Kept so it can be run as is when Apple container is
taken up; questions 3 and 4 (Apple container) stay open until then.*

Needs `container` installed (github.com/apple/container; macOS 26 or later) and
`container system start` run once. If a flag below differs in your version,
`container run --help` has the current one; note what you used.

**Setup**, in the repo root, three terminals:

```sh
python3 docs/spikes/s3-sandbox-reachability/fake_upstream.py                      # terminal 1
VALET_S3_KEY=sk-fake target/debug/valet --config docs/spikes/s3-sandbox-reachability/valet.toml   # terminal 2
```

Terminal 3 runs the steps.

| Step | Do | Expected | Result |
|---|---|---|---|
| C1 | `container run --rm docker.io/curlimages/curl -s -m 5 http://192.168.64.1:18090/v1/models -H 'Authorization: Bearer test'; echo "exit $?"` | Fails (exit 7 or 28): valet listens only on the Mac's `127.0.0.1`. Contrast with Docker (D2), where loopback *is* reachable | |
| C1b | Same with `http://host.container.internal:18090/…`, then `http://host.docker.internal:18090/…` | Probably exit 6 (name not found). **If either reaches valet** (a 421 from it, visible in terminal 2), Apple container forwards to loopback like Docker, and C2–C4 matter much less: note which name worked | |
| C2 | `container run --rm docker.io/alpine ip route`; on the Mac `ifconfig \| grep -B4 'inet 192.168.64'` | The default route's gateway (expected `192.168.64.1`), and the Mac interface holding it (a `bridge1xx`). If the gateway differs, use it in `valet-bridge.toml` and below | |
| C3 | Stop valet in terminal 2; start it with `--config docs/spikes/s3-sandbox-reachability/valet-bridge.toml`. Then `container run --rm docker.io/curlimages/curl -sN http://192.168.64.1:18090/v1/chat/completions -H 'Authorization: Bearer test' -d '{"model":"test/model","stream":true}'` | valet starts (`valet listening address=192.168.64.1:18090`); the container gets 20 chunks one by one, then `[DONE]`; terminal 2 logs `status=200` | |
| C4 | Stop valet. `container system stop`. On the Mac: `ifconfig \| grep 'inet 192.168.64'`. Start valet with `valet-bridge.toml` again | **Most likely to surprise.** Expected: no `192.168.64.1` on the Mac any more, and valet exits with `cannot listen on 192.168.64.1:18090: Can't assign requested address`. If the address stays and valet starts, binding at login works | |
| C5 | `container system start`. `mkdir -p /tmp/s3sock && python3 docs/spikes/s3-sandbox-reachability/unix_http.py /tmp/s3sock/valet.sock &`, then `container run --rm -v /tmp/s3sock:/run/valet docker.io/curlimages/curl -s -m 5 --unix-socket /run/valet/valet.sock http://valet/x; echo "exit $?"` | Probably exit 7, as with Docker (D5). If it prints `{"via":"unix socket on the Mac"}`, a socket listener would serve Apple container | |

Afterwards: stop valet, the fake upstream and `unix_http.py`; `rm -rf /tmp/s3sock`.

## Verdict

Answered for Docker Desktop (questions 1, 2, 4); questions 3 and 4 for Apple container
are open, since that half was not run.

- **Docker Desktop needs no new listener.** The existing loopback listener serves it,
  with `host.docker.internal:<port>` added to `hosts`: a config line and a README
  section, no code.
- **A Unix socket listener does not serve Docker Desktop.** Unless C5 shows Apple
  container differs, the socket listener has no user here and can leave M3's scope.
- TLS is not needed for either: both are networks on this Mac (Docker's through
  loopback, Apple container's host-only bridge).
- **Apple container is the only known reason for a further TCP listener** (on its
  bridge address), and whether it needs one at all is open (C1b), as is whether that
  address exists at login (C4). Until it is taken up, further listeners, TLS, the Unix
  socket and `allow_any_interface` have no user.
