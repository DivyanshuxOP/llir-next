"""Deliver staging test notifications. Caller persists incident ID and delivery state."""
import json
import os
import re
import time
from datetime import datetime, timezone
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path


class DeliveryError(Exception):
    """Sanitized delivery failure."""


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def endpoint():
    value = os.environ.get("A3_STAGE_WEBHOOK_URL", "")
    if not value and os.environ.get("A3_STAGE_WEBHOOK_FILE"):
        try:
            value = Path(os.environ["A3_STAGE_WEBHOOK_FILE"]).read_text(encoding="utf-8").strip()
        except OSError:
            raise DeliveryError("Cannot read private endpoint file") from None
    try:
        parsed = urllib.parse.urlsplit(value)
        if parsed.scheme != "https" or not parsed.hostname or parsed.username or parsed.password or parsed.fragment:
            raise ValueError()
        _ = parsed.port
    except ValueError:
        raise DeliveryError("HTTPS endpoint required") from None
    return value


def deliver(incident_id, state, *, discord=False, url=None):
    """Return non-secret receipt metadata after a successful HTTP response."""
    if not re.fullmatch(r"[A-Za-z0-9_-]{1,80}", incident_id) or state not in ("firing", "resolved"):
        raise ValueError("Invalid incident ID or state")
    url = endpoint() if url is None else url
    event_id = f"{incident_id}:{state}"
    event = {"source": "a3-staging-test", "incident_id": incident_id,
             "event_id": event_id, "state": state}
    payload = {"content": f"A3 staging test {state} | incident {incident_id} | event {event_id}"} if discord else event
    req = urllib.request.Request(url, data=json.dumps(payload).encode(),
                                 headers={"Content-Type": "application/json",
                                          "User-Agent": "LLIR-A3-Staging-Alert/1.0"}, method="POST")
    try:
        with urllib.request.build_opener(NoRedirect()).open(req, timeout=8) as response:
            status = response.status
            if not 200 <= status < 300:
                raise DeliveryError(f"Webhook returned HTTP {status}")
    except urllib.error.HTTPError as exc:
        status = exc.code
        exc.close()
        raise DeliveryError(f"Webhook returned HTTP {status}") from None
    except (OSError, urllib.error.URLError, ValueError):
        raise DeliveryError("Webhook delivery failed; outcome may be unknown") from None
    return {"event_id": event_id, "http_status": status}


def timed_deliver(incident_id, state, *, discord=False, url=None):
    """Record transport acknowledgement timing without exposing the endpoint."""
    started = time.monotonic()
    receipt = deliver(incident_id, state, discord=discord, url=url)
    return dict(receipt, acknowledged_utc=datetime.now(timezone.utc).isoformat(),
                delivery_seconds=round(time.monotonic() - started, 6))
