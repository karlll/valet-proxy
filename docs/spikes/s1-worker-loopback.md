# Spike S1: loopback calls from a waos dedicated worker

*Date: 2026-12-03. Status: done. Browser run by Karl, Chrome, 2026-12-03. Outline: [`../PLAN.md`](../PLAN.md), "Spike S1". Decision it feeds: D12 in [`../architecture.md`](../architecture.md). Board: #1.*

## Question

waos makes its network calls with `fetch` in the **kernel worker** (a dedicated worker;
`host/src/net.js` in the waos repo), always in CORS mode. M0's exit criterion needs an
agent there to make a streamed chat call to `http://127.0.0.1:8080`. Four things are
unknown:

1. On `https://waos.computer`, does Chrome show its "Loopback network" prompt for a
   request from the worker, and does the request wait for the answer or fail at once?
2. Once allowed, do the preflight and the streamed `POST` work, from both
   `https://waos.computer` and the dev server `http://localhost:5173`? Do the SSE chunks
   reach the program one at a time, or in one lump at the end?
3. Does an error that carries CORS headers (a 401) reach the program as a status, while
   one without them turns into `ECONNREFUSED`?
4. Does stopping the reader abort the `fetch` and close the connection promptly?

Already known from waos's own docs (`docs/waos-doc/13-network.md`, waos decision #96):
the public site keeps Chrome's loopback permission at its default (a prompt), LAN
addresses are blocked, and a plain `GET` to a loopback server that sends
`Access-Control-Allow-Origin` works. That covers simple requests. It doesn't cover
preflights, streaming or aborts.

## Method

[`s1-worker-loopback/server.py`](s1-worker-loopback/server.py) is a stand-in for valet,
using the Python standard library only. It applies the PRD's rules: the `Host` check,
the `Origin` check, preflights, the token `spike-token`, and CORS headers on every
response to an allowed origin, errors included. It sends 10 fake SSE chunks 0.5 s
apart. It logs every request with its headers, and logs `CLIENT DISCONNECTED` when a
stream's reader goes away. `POST /v1/nocors` always answers 401 *without* CORS headers,
as the contrast case.

The calls are made with waos's `/bin/fetch`
(`fetch [-i] [-X METHOD] [-H 'Name: value']... [-d DATA] URL`). It runs
`net_http_open`, so the `fetch` happens in the kernel worker, the same path an agent's
calls take.

### Checked with curl (2026-12-03)

The server itself behaves as specified, so the browser run only has to answer
questions 1–4:

| Request | Answer |
|---|---|
| Preflight from `https://waos.computer`, with `Access-Control-Request-Private-Network: true` | 204, with Allow-Origin (echoed), Allow-Methods, Allow-Headers, Max-Age 600, `Vary: Origin`, Allow-Private-Network |
| Preflight from `https://evil.example`; preflight to `/v1/other` | 403, no CORS headers |
| `Host: evil.example` | 421 `misdirected: use 127.0.0.1:8080` |
| Wrong token, `Origin: https://waos.computer` | 401 with `Access-Control-Allow-Origin` and an OpenAI-format error |
| `/v1/nocors` | 401, no CORS headers |
| `{"stream": true}` | 10 chunks 0.50 s apart, then `data: [DONE]` |
| Reader stops after 3 lines | `CLIENT DISCONNECTED after 4 chunks`, about 1 s after the reader stopped |

## Hand check (Karl)

**Setup.** In this repo: `python3 docs/spikes/s1-worker-loopback/server.py`. Leave it
running and watch its log. Every step below names what the log should show.

### Part A: dev server, `http://localhost:5173`

Start waos's dev server (`npm run dev` in `waos/host`), open `http://localhost:5173` in
Chrome, and open a terminal in waos.

1. `fetch -i http://127.0.0.1:8080/spike/ping`
   **Expect:** `HTTP 200`, the headers, then `pong from the S1 spike server`. No
   permission prompt, because the page itself is on a loopback origin. Log: `GET /spike/ping`
   with `Origin: http://localhost:5173`, then `-> 200 pong`.
2. `fetch -i -X POST -H 'Authorization: Bearer spike-token' -H 'Content-Type: application/json' -d '{"stream":true}' http://127.0.0.1:8080/v1/chat/completions`
   **Expect:** `HTTP 200` with `content-type: text/event-stream`, then 10 `data:` lines
   arriving **one at a time, about half a second apart**, then `data: [DONE]`. Log:
   first an `OPTIONS` with `Access-Control-Request-Headers: authorization,content-type`
   and `-> 204 preflight allowed`, then the `POST`.
   **Contrast:** all 10 lines appearing together after 5 s means something buffers the
   stream (waos or the browser), and M0 would fail its streaming criterion.
3. Step 2 again with `Bearer wrong`, then `echo $?`.
   **Expect:** `HTTP 401` and the JSON error body `invalid proxy token`; exit status 0.
4. `fetch -i -X POST -H 'Authorization: Bearer wrong' -H 'Content-Type: application/json' -d '{}' http://127.0.0.1:8080/v1/nocors`, then `echo $?`.
   **Expect:** `blocked or unreachable (the server may not allow cross-origin requests)`;
   exit status 2. Log: the POST **did** arrive and got `-> 401 (no CORS headers)`.
   **Contrast with step 3:** same status from the server, but without CORS headers the
   program cannot see it. This is why the PRD puts CORS headers on every error.
5. `fetch -X POST -H 'Authorization: Bearer spike-token' -H 'Content-Type: application/json' -d '{"stream":true}' http://127.0.0.1:8080/v1/chat/completions | head -n 3`
   **Expect:** the first lines print, and the shell prompt returns after about a second.
   Log: `CLIENT DISCONNECTED after N chunks` within about 1 s, and **no** `stream complete`.

### Part B: the public site, `https://waos.computer`

0. Reset the permission so the prompt can be seen: site-information icon at the left of
   the address bar → Site settings → **Loopback network** → **Ask**. Reload waos and
   open a terminal.
1. `fetch -i http://127.0.0.1:8080/spike/ping`
   **Expect:** Chrome's **"Loopback network"** prompt on the waos tab. **Note down:**
   (a) whether it appears at all for a request from the worker; (b) whether `fetch`
   waits for your answer or fails at once with `blocked or unreachable`; (c) whether the
   log shows the request before you answer. Click **Allow**, and run the command again
   if it failed. Then expect the same as A1, with `Origin: https://waos.computer`.
2.–5. Repeat A2–A5 here. Note anything different. Also note whether the preflight in the
   log carries `Access-Control-Request-Private-Network: true`.
6. *(Optional)* Set Loopback network to **Block** and run B1 again.
   **Expect:** `blocked or unreachable`, and **nothing** in the server log, because the
   request never left the browser. Set it back to **Ask** afterwards.

**Most likely to go wrong:** B1 (the prompt for a request from a worker, and what the
`fetch` does while the prompt is open), then A2/B2 (streaming arriving in one lump). If
`/bin/fetch` is missing on waos.computer, say so: the public deployment may not have M5
yet, and Part A alone answers questions 2–4.

## Results

Run by Karl in Chrome on 2026-12-03.

| Step | Result |
|---|---|
| A1 ping | As expected: `HTTP 200`, pong, no prompt |
| A2 stream | As expected: preflight 204, then 10 chunks arriving one at a time |
| A3 401 with CORS | As expected: `HTTP 401` and the JSON body readable, exit 0 |
| A4 401 without CORS | As expected: `blocked or unreachable`, exit 2, though the server sent its 401 |
| A5 abort | As expected: `CLIENT DISCONNECTED` logged, no `stream complete` |
| B1 prompt | (a) The "Loopback network" prompt **appears** for a request from the worker. (b) `fetch` **waits** for the answer instead of failing. (c) The request **does not reach the server** until the prompt is answered. After Allow: as A1 |
| B2–B5 | Same as A2–A5 |
| B6 block | Not run (optional) |

Not recorded: whether the preflight carried `Access-Control-Request-Private-Network: true`.

## Verdict

**M0's browser exit criterion holds as written; the design does not change.** The answers
to the four questions:

1. On `https://waos.computer` Chrome shows the Loopback network prompt for a `fetch` from
   the kernel worker. The `fetch` stays pending until the user answers, and nothing
   reaches the proxy before that.
2. Preflight and streamed `POST` work from the worker on both origins, and SSE chunks
   reach the program as they are sent, with no buffering in waos or the browser.
3. A 401 with CORS headers reaches the program as a status and body. Without them, the
   same 401 becomes `ECONNREFUSED`. This confirms the PRD's rule that every error carries
   CORS headers.
4. Stopping the reader aborts the `fetch`, and the server sees the disconnect within
   about a second, so F7 (cancel upstream on disconnect) can be tested end to end.

**Consequences, none of which changes a decision:**

- **The user's first call waits on a person.** The prompt blocks the agent's first call
  until the user answers, and the proxy cannot see or log such a pending call. The setup
  documentation (M1) should say to grant Loopback network for the site before starting
  an agent, and how to revoke it. Agent harnesses with short request timeouts may time
  out on that first call.
- **A blocked permission looks like a dead proxy.** If the user blocks the permission,
  the agent sees `ECONNREFUSED`, and the proxy logs nothing, because the request never
  leaves the browser. Troubleshooting docs should list this cause first.
- **Answering Private Network Access stays as specified.** It costs nothing, though this
  Chrome run did not show whether it is still asked for.
